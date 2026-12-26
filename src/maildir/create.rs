//! # Maildir create
//!
//! I/O-free coroutine creating a Maildir with its cur/new/tmp subdirs.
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
//! app.maildir_create(&session, "inbox").unwrap();
//! # }
//! ```

use core::{error::Error, fmt};

use alloc::collections::BTreeSet;

use io_free::io::Io;
use io_fs::FsAsk;
use log::debug;

use crate::{
    coroutine::{MaildirFsError, MaildirIo, at},
    maildir::{CUR, NEW, TMP},
    path::MaildirPath,
    store::MaildirStore,
};

/// Failure causes of [`maildir_create`].
#[derive(Clone, Debug)]
pub enum MaildirCreateError {
    /// The name resolves outside the store or onto a subdirectory.
    NotAFolder(MaildirPath),
    /// A directory could not be created.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirCreateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAFolder(name) => write!(
                f,
                "Maildir create failed: `{name}` names neither the store root nor a folder below it"
            ),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirCreateError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirFsError> for MaildirCreateError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Creates the Maildir `name` resolves to under `store`, together with
/// its cur, new and tmp subdirectories, each with its missing parents.
///
/// A name [`MaildirStore::names_maildir`] rejects is refused before any
/// request, nothing created.
pub async fn maildir_create<V: MaildirIo>(
    io: Io<V>,
    store: &MaildirStore,
    name: &MaildirPath,
) -> Result<(), MaildirCreateError> {
    if !store.names_maildir(name) {
        return Err(MaildirCreateError::NotAFolder(name.clone()));
    }

    let root = store.resolve(name);
    let cur = root.join(CUR);
    let new = root.join(NEW);
    let tmp = root.join(TMP);

    for path in BTreeSet::from_iter([root, cur, new, tmp]) {
        io.dir_create(path.as_str()).await.map_err(at(&path))?;
    }

    debug!("created maildir");
    Ok(())
}
