//! # Entry move
//!
//! I/O-free coroutine moving a Maildir entry to another Maildir.
//!
//! Moving relocates the entry into `target` under a freshly minted
//! Maildir unique name (from inputs asked of the host, like
//! [`maildir_entry_store`]) instead of reusing the source basename.
//! Reusing the source name would carry folder-specific metadata baked
//! into it by other tools, e.g. mbsync's `,U=<uid>` infix valid only in
//! the source folder, into the destination, corrupting its sync state
//! and risking a silent overwrite of a same-named entry. The source
//! flags are preserved.
//!
//! [`maildir_entry_store`]: crate::entry::store::maildir_entry_store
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
//! let source = app.maildir_load(&session, "inbox").unwrap();
//! let target = app.maildir_load(&session, "archive").unwrap();
//!
//! let id = "1700000000.1.M0P1.host";
//! let id = app
//!     .maildir_entry_move(&session, id, &source, &target, None)
//!     .unwrap();
//!
//! println!("moved as {id}");
//! # }
//! ```

use core::{error::Error, fmt};

use alloc::{collections::BTreeSet, string::String};

use io_free::io::Io;
use log::debug;

use crate::{
    coroutine::{MaildirFsError, MaildirIo, dir_sync, path_free, rename},
    dovecot::{load::MaildirDovecotLoadError, store::MaildirDovecotStoreError},
    entry::{
        MaildirUnique,
        copy::{target_path, transfer_flags},
        locate::{MaildirEntryLocateError, maildir_entry_locate},
        mint_id,
    },
    maildir::{Maildir, MaildirSubdir},
    options::MaildirOptions,
    path::MaildirFsPath,
};

/// Failure causes of [`maildir_entry_move`].
#[derive(Clone, Debug)]
pub enum MaildirEntryMoveError {
    /// The source entry could not be located.
    Locate(MaildirEntryLocateError),
    /// The keyword file of the source could not be read.
    DovecotLoad(MaildirDovecotLoadError),
    /// The slots of the keywords could not be allocated in the target.
    DovecotStore(MaildirDovecotStoreError),
    /// The rename or a flush failed.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirEntryMoveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locate(err) => fmt::Display::fmt(err, f),
            Self::DovecotLoad(err) => fmt::Display::fmt(err, f),
            Self::DovecotStore(err) => fmt::Display::fmt(err, f),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirEntryMoveError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Locate(err) => err.source(),
            Self::DovecotLoad(err) => err.source(),
            Self::DovecotStore(err) => err.source(),
            Self::Fs(err) => err.source(),
        }
    }
}

impl From<MaildirEntryLocateError> for MaildirEntryMoveError {
    fn from(err: MaildirEntryLocateError) -> Self {
        Self::Locate(err)
    }
}

impl From<MaildirDovecotLoadError> for MaildirEntryMoveError {
    fn from(err: MaildirDovecotLoadError) -> Self {
        Self::DovecotLoad(err)
    }
}

impl From<MaildirDovecotStoreError> for MaildirEntryMoveError {
    fn from(err: MaildirDovecotStoreError) -> Self {
        Self::DovecotStore(err)
    }
}

impl From<MaildirFsError> for MaildirEntryMoveError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Moves the entry `id` of `source` into `target` under a unique name,
/// returning the id the moved entry got; `None` target_subdir keeps the
/// source subdir.
///
/// The inputs of the name (the wall clock, the process id and the host
/// name) are asked of the host once the entry is located and its flags
/// known, with a process-wide counter.
///
/// The move is one rename, so the entry exists at exactly one of its
/// two paths at any instant; the source and the target directories are
/// flushed after it. Keyword letters are renamed as a copy renames them,
/// see [`maildir_entry_copy`](crate::entry::copy::maildir_entry_copy).
///
/// The move replaces nothing: a name taken in the target subdirectory
/// fails it with
/// [`FsError::AlreadyExists`](io_fs::FsError::AlreadyExists)
/// naming that name, the entry left where it was. The name is probed
/// just before the rename, which narrows but does not close the race
/// with another process taking it.
pub async fn maildir_entry_move<V: MaildirIo>(
    io: Io<V>,
    id: &str,
    source: &Maildir,
    target: &Maildir,
    target_subdir: Option<MaildirSubdir>,
    options: &MaildirOptions,
) -> Result<String, MaildirEntryMoveError> {
    let located = maildir_entry_locate(io, source, id).await?;
    let subdir = target_subdir.unwrap_or(located.subdir.clone());
    let flags =
        transfer_flags::<_, MaildirEntryMoveError>(io, source, target, &subdir, &located, options);
    let flags = flags.await?;

    let id = mint_id(&MaildirUnique::ask(io).await, target.separator);
    let path = target_path(target, &subdir, &id, &flags);

    let dirs = [&located.path, &path].map(|path| path.parent().unwrap_or_default());
    let dirs: BTreeSet<MaildirFsPath> = dirs.into_iter().map(MaildirFsPath::from).collect();

    path_free(io, &path).await?;
    rename(io, &located.path, &path).await?;

    for dir in &dirs {
        dir_sync(io, dir).await?;
    }

    debug!("moved entry");
    Ok(id)
}
