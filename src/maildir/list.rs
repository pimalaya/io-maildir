//! # Maildir list
//!
//! I/O-free coroutine listing every Maildir reachable from a store's
//! root.
//!
//! ## Example
//!
//! ```rust,no_run
//! # #[cfg(all(feature = "client", feature = "std"))]
//! # {
//! use io_free::app;
//! use io_maildir::client::{MaildirRun, MaildirSession};
//!
//! app! {
//!     env: io_env_std;
//!     fs: io_fs_std;
//!     time: io_time_std;
//! }
//!
//! let mut app = App::new(&());
//! let session = MaildirSession::new("/path/to/root");
//!
//! for maildir in app.maildir_list(&session).unwrap().maildirs {
//!     println!("{}", maildir.path());
//! }
//! # }
//! ```

use core::{error::Error, fmt};

use alloc::{collections::BTreeSet, string::String, vec::Vec};

use io_free::io::Io;
use io_fs::{FsAsk, FsError, dir::FsDirEntry, path::FsKind};
use log::{debug, warn};

use crate::{
    coroutine::{MaildirFsError, MaildirIo, at, is_kind},
    maildir::{CUR, Maildir, NEW, TMP},
    path::MaildirFsPath,
    store::MaildirStore,
};

/// Failure causes of [`maildir_list`].
#[derive(Clone, Debug)]
pub enum MaildirListError {
    /// The host interrupted a request.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirListError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
        }
    }
}

impl From<MaildirFsError> for MaildirListError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// The Maildirs [`maildir_list`] found, and the folders it could not
/// read.
#[derive(Clone, Debug, Default)]
pub struct MaildirListing {
    /// The Maildirs found.
    pub maildirs: BTreeSet<Maildir>,
    /// The folders and folder links that could not be read, in walk
    /// order.
    pub unreadable: Vec<MaildirUnreadableFolder>,
}

/// A folder or folder link [`maildir_list`] could not read.
#[derive(Clone, Debug)]
pub struct MaildirUnreadableFolder {
    /// The folder, or the link, that could not be read.
    pub path: MaildirFsPath,
    /// The failure, naming the path.
    pub error: MaildirFsError,
}

/// Lists every Maildir reachable from the root of `store`.
///
/// Default layout (`store.maildirpp == false`) is fs: subfolders are
/// real nested directories, each with its own cur/new/tmp, and the
/// walk reads the whole tree, one folder at a time (plain Maildir is
/// the no-subfolders degenerate case). With `store.maildirpp == true`
/// the root is itself INBOX and subfolders are dot-prefixed siblings of
/// cur/new/tmp at the root, with no recursion.
///
/// A folder is a Maildir when it holds the directories cur, new and tmp,
/// read from its own listing, or probed one by one when it is not read
/// (a Maildir++ subfolder) or cannot be. Only the children that are
/// directories (a symbolic link to one included) are walked, so the
/// plain files a store holds beside its folders are skipped.
///
/// A folder that cannot be read is returned in
/// [`MaildirListing::unreadable`], and the walk goes on past it; a
/// folder gone when read is no failure. A symbolic link to a folder the
/// walk already reached (an ancestor included) is skipped with a
/// warning, so a link back to the root lists nothing twice. Only an
/// interruption ends the walk.
pub async fn maildir_list<V: MaildirIo>(
    io: Io<V>,
    store: &MaildirStore,
) -> Result<MaildirListing, MaildirListError> {
    let separator = store.separator;
    let mut listing = MaildirListing::default();
    let mut reached = BTreeSet::new();
    let mut pending = BTreeSet::from([store.root.clone()]);

    while !pending.is_empty() {
        let mut next = BTreeSet::new();

        for folder in pending {
            let unreadable = &mut listing.unreadable;
            let entries = read_folder(io, &folder, &mut reached, unreadable).await?;

            let is_maildir = match &entries {
                Some(entries) => holds_subdirs(entries),
                None => probe_subdirs(io, &folder).await?,
            };

            for entry in entries.unwrap_or_default() {
                let name = entry.name.as_str();

                if name == CUR || name == NEW || name == TMP {
                    continue;
                }

                if store.maildirpp != name.starts_with('.') {
                    continue;
                }

                let child = folder.join(name);

                if store.maildirpp {
                    if probe_subdirs(io, &child).await? {
                        let root = child;
                        listing.maildirs.insert(Maildir { root, separator });
                    }
                } else if entry.kind == FsKind::Dir {
                    next.insert(child);
                }
            }

            if is_maildir {
                let root = folder;
                listing.maildirs.insert(Maildir { root, separator });
            }
        }

        pending = next;
    }

    debug!("listed {} maildirs", listing.maildirs.len());
    Ok(listing)
}

/// The entries of the folder `path` for the walk, `reached` holding the
/// canonical folders walked so far; `None` when it cannot be read.
///
/// A folder that cannot be read and a folder link that cannot be
/// resolved go to `unreadable`, and a link to a folder already reached
/// is left out with a warning. A missing folder holds nothing.
async fn read_folder<V: MaildirIo>(
    io: Io<V>,
    path: &MaildirFsPath,
    reached: &mut BTreeSet<String>,
    unreadable: &mut Vec<MaildirUnreadableFolder>,
) -> Result<Option<Vec<FsDirEntry>>, MaildirFsError> {
    match io.path_canonicalize(path.as_str()).await {
        Ok(canonical) => {
            reached.insert(canonical);
        }
        Err(FsError::Interrupted) => return Err(at(path)(FsError::Interrupted)),
        Err(_) => {}
    }

    let entries = match io.dir_read(path.as_str()).await {
        Ok(entries) => entries,
        Err(FsError::NotFound) => return Ok(Some(Vec::new())),
        Err(FsError::Interrupted) => return Err(at(path)(FsError::Interrupted)),
        Err(err) => {
            debug!("skip folder {path}: {err}");
            let error = MaildirFsError::new(path.clone(), err);
            let path = path.clone();
            unreadable.push(MaildirUnreadableFolder { path, error });
            return Ok(None);
        }
    };

    let mut kept = Vec::with_capacity(entries.len());

    for entry in entries {
        if entry.link && entry.kind == FsKind::Dir {
            let child = path.join(&entry.name);

            match io.path_canonicalize(child.as_str()).await {
                Ok(target) if reached.insert(target.clone()) => {}
                Ok(target) => {
                    warn!("skip folder {child}: it links to {target}, already listed");
                    continue;
                }
                Err(FsError::Interrupted) => return Err(at(&child)(FsError::Interrupted)),
                Err(err) => {
                    debug!("skip folder {child}: {err}");
                    let error = MaildirFsError::new(child.clone(), err);
                    unreadable.push(MaildirUnreadableFolder { path: child, error });
                    continue;
                }
            }
        }

        kept.push(entry);
    }

    Ok(Some(kept))
}

/// Whether `entries` hold the directories cur, new and tmp.
fn holds_subdirs(entries: &[FsDirEntry]) -> bool {
    let subdir = |name| {
        let mut entries = entries.iter();
        entries.any(|entry| entry.name == name && entry.kind == FsKind::Dir)
    };

    subdir(CUR) && subdir(NEW) && subdir(TMP)
}

/// Whether the folder `path` holds the directories cur, new and tmp,
/// each probed.
async fn probe_subdirs<V: MaildirIo>(
    io: Io<V>,
    path: &MaildirFsPath,
) -> Result<bool, MaildirFsError> {
    for subdir in [CUR, NEW, TMP] {
        if !is_kind(io, &path.join(subdir), FsKind::Dir).await? {
            return Ok(false);
        }
    }

    Ok(true)
}
