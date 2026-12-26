//! # Entry list
//!
//! I/O-free coroutine listing entries (no body) in a Maildir.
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
//! let maildir = app.maildir_load(&session, "inbox").unwrap();
//!
//! for entry in app.maildir_entry_list(&maildir).unwrap() {
//!     println!("{}", entry.path());
//! }
//! # }
//! ```

use core::{error::Error, fmt};

use alloc::collections::BTreeSet;

use io_free::io::Io;
use io_fs::path::FsKind;
use log::debug;

use crate::{
    coroutine::{MaildirFsError, MaildirIo},
    entry::{
        MAX_DIR_READS, MaildirEntry,
        locate::{is_gone, read_subdirs},
    },
    maildir::{Maildir, MaildirSubdir},
    path::MaildirFsPath,
};

/// Failure causes of [`maildir_entry_list`].
#[derive(Clone, Debug)]
pub enum MaildirEntryListError {
    /// Every read listed a name that was gone when its kind was read.
    Unstable(MaildirFsPath),
    /// A subdirectory could not be read.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirEntryListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unstable(path) => write!(
                f,
                "Maildir messages list failed: {path} kept changing while it was read"
            ),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirEntryListError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirFsError> for MaildirEntryListError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Lists every entry of `maildir` from one read of `new/` and one of
/// `cur/`; bodies are not read.
///
/// Only regular files are listed, dotfiles left out, from the kinds the
/// reads give: no request per entry. A name reported
/// [`FsKind::Missing`] was renamed or removed while the host read: the
/// subdirectories are read again rather than the entry left out, and
/// the listing fails if that keeps happening. A symbolic link to nothing
/// is no entry, and no reason to read again.
pub async fn maildir_entry_list<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
) -> Result<BTreeSet<MaildirEntry>, MaildirEntryListError> {
    let subdirs = [MaildirSubdir::New, MaildirSubdir::Cur];

    for _ in 0..MAX_DIR_READS {
        let mut found = BTreeSet::new();
        let mut gone = false;

        for (subdir, entries) in read_subdirs(io, maildir, &subdirs).await? {
            let dir = maildir.subdir(&subdir);

            for entry in entries {
                if entry.name.starts_with('.') {
                    continue;
                }

                if entry.kind == FsKind::File {
                    found.insert(maildir.entry(dir.join(&entry.name)));
                } else if is_gone(&entry) {
                    gone = true;
                }
            }
        }

        if !gone {
            debug!("listed {} entries", found.len());
            return Ok(found);
        }
    }

    Err(MaildirEntryListError::Unstable(maildir.path().clone()))
}
