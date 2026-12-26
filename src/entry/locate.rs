//! # Entry locate
//!
//! I/O-free coroutine locating a Maildir entry by its ID.
//!
//! ## Example
//!
//! ```rust,no_run
//! # #[cfg(all(feature = "client", feature = "std"))]
//! # {
//! use io_free::app;
//! use io_maildir::{
//!     client::{MaildirRun, MaildirSession},
//!     entry::locate::MaildirEntryLocateOutput,
//! };
//!
//! app! {
//!     env: io_env_std;
//!     fs: io_fs_std;
//!     time: io_time_std;
//! }
//!
//! let mut app = App::new(&());
//! let session = MaildirSession::new("/path/to/root");
//! let maildir = app.maildir_load(&session, "inbox").unwrap();
//!
//! let MaildirEntryLocateOutput { path, subdir, flags } = app
//!     .maildir_entry_locate(&maildir, "1700000000.1.M0P1.host")
//!     .unwrap();
//!
//! println!("found {path} in /{subdir} with flags `{flags}`");
//! # }
//! ```

use core::{error::Error, fmt};

use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec::Vec,
};

use io_free::io::Io;
use io_fs::{dir::FsDirEntry, path::FsKind};
use log::{debug, trace};

use crate::{
    coroutine::{MaildirFsError, MaildirIo, dir_entries, is_kind},
    entry::{MAX_DIR_READS, is_reserved},
    flag::MaildirFlags,
    maildir::{Maildir, MaildirSubdir},
    path::MaildirFsPath,
};

/// Failure causes of [`maildir_entry_locate`].
#[derive(Clone, Debug)]
pub enum MaildirEntryLocateError {
    /// No entry with the given ID exists in the Maildir.
    NotFound(String),
    /// A subdirectory could not be read.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirEntryLocateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => {
                write!(f, "Maildir message locate failed: message {id} not found")
            }
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirEntryLocateError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirFsError> for MaildirEntryLocateError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Successful output of [`maildir_entry_locate`].
#[derive(Clone, Debug)]
pub struct MaildirEntryLocateOutput {
    /// The filesystem path of the located entry.
    pub path: MaildirFsPath,
    /// The subdir the entry was found in.
    pub subdir: MaildirSubdir,
    /// The flags parsed from the entry file name.
    pub flags: MaildirFlags,
}

/// Locates the entry of `maildir` named `id`, an exact logical ID or a
/// complete basename.
///
/// A complete basename is probed in `new/`, `tmp/` then `cur/`, one
/// request each until one is a regular file; on a miss `new/` and `cur/`
/// are read and matched by logical ID, and read again while a matching
/// name is reported gone. An `id` that can name no entry (empty, hidden,
/// holding a reserved character) is not found, before any request.
pub async fn maildir_entry_locate<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    id: &str,
) -> Result<MaildirEntryLocateOutput, MaildirEntryLocateError> {
    if !is_entry_name(id, maildir.separator) {
        return Err(MaildirEntryLocateError::NotFound(id.into()));
    }

    let exact = [
        (maildir.new(), MaildirSubdir::New),
        (maildir.tmp(), MaildirSubdir::Tmp),
        (maildir.cur(), MaildirSubdir::Cur),
    ];

    for (dir, subdir) in exact {
        let path = dir.join(id);

        if is_kind(io, &path, FsKind::File).await? {
            let entry = maildir.entry(path);
            let out = MaildirEntryLocateOutput {
                flags: entry.flags(),
                path: entry.into(),
                subdir,
            };
            debug!("located entry");
            trace!("path: {}", out.path);
            return Ok(out);
        }
    }

    let ids = BTreeSet::from([String::from(id)]);
    let subdirs = [MaildirSubdir::New, MaildirSubdir::Cur];

    for reads in 1..=MAX_DIR_READS {
        let entries = read_subdirs(io, maildir, &subdirs).await?;
        let (mut found, gone) = scan(maildir, &ids, entries);

        match found.remove(id) {
            Some(out) => {
                debug!("located entry");
                trace!("path: {}", out.path);
                return Ok(out);
            }
            None if gone && reads < MAX_DIR_READS => continue,
            None => break,
        }
    }

    Err(MaildirEntryLocateError::NotFound(id.into()))
}

/// Returns `true` when `id` can name an entry of a Maildir whose info
/// separator is `separator`: not empty, not hidden and holding no
/// reserved character.
pub(crate) fn is_entry_name(id: &str, separator: char) -> bool {
    let reserved = |c| is_reserved(c, separator);
    !id.is_empty() && !id.starts_with('.') && !id.contains(reserved)
}

/// The entries of each of `subdirs` of `maildir`, in order, a missing
/// one holding none.
pub(crate) async fn read_subdirs<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    subdirs: &[MaildirSubdir],
) -> Result<Vec<(MaildirSubdir, Vec<FsDirEntry>)>, MaildirFsError> {
    let mut read = Vec::with_capacity(subdirs.len());

    for subdir in subdirs {
        let entries = dir_entries(io, &maildir.subdir(subdir)).await?;
        read.push((subdir.clone(), entries));
    }

    Ok(read)
}

/// Whether an entry of a directory listing was gone when the host read
/// its kind: renamed or removed meanwhile. A symbolic link to nothing is
/// there, only dangling.
pub(crate) fn is_gone(entry: &FsDirEntry) -> bool {
    entry.kind == FsKind::Missing && !entry.link
}

/// Finds the best match of each of `ids` among the `entries` of the
/// subdirectories of `maildir`, and tells whether a matching name was
/// gone when its kind was read.
///
/// A complete name wins over a logical id, then `new/` over `tmp/` over
/// `cur/`, then the first path in order. `tmp/` matches by complete name
/// only, and only a regular file matches.
pub(crate) fn scan(
    maildir: &Maildir,
    ids: &BTreeSet<String>,
    entries: Vec<(MaildirSubdir, Vec<FsDirEntry>)>,
) -> (BTreeMap<String, MaildirEntryLocateOutput>, bool) {
    let mut best: BTreeMap<&String, (u8, MaildirFsPath, MaildirSubdir)> = BTreeMap::new();
    let mut gone = false;

    for (subdir, names) in entries {
        let rank = match subdir {
            MaildirSubdir::New => 0,
            MaildirSubdir::Tmp => 1,
            MaildirSubdir::Cur => 2,
        };
        let dir = maildir.subdir(&subdir);

        for entry in names {
            let name = entry.name.as_str();

            if name.starts_with('.') {
                continue;
            }

            let logical = match name.rsplit_once(maildir.separator) {
                Some((id, _)) if subdir != MaildirSubdir::Tmp => ids.get(id),
                _ => None,
            };
            let matches = [(ids.get(name), rank), (logical, rank + 3)];

            for (id, rank) in matches {
                let Some(id) = id else {
                    continue;
                };

                if is_gone(&entry) {
                    gone = true;
                }

                let path = dir.join(name);
                let held = best.get(id).map(|(rank, path, _)| (*rank, path));
                if entry.kind == FsKind::File && held.is_none_or(|held| (rank, &path) < held) {
                    best.insert(id, (rank, path, subdir.clone()));
                }
            }
        }
    }

    let found = best.into_iter().map(|(id, (_, path, subdir))| {
        let entry = maildir.entry(path);
        let out = MaildirEntryLocateOutput {
            flags: entry.flags(),
            path: entry.into(),
            subdir,
        };
        (id.clone(), out)
    });

    (found.collect(), gone)
}
