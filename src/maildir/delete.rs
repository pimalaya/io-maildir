//! # Maildir delete
//!
//! I/O-free coroutine deleting a Maildir and all its contents.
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
//! app.maildir_delete(&session, "inbox").unwrap();
//! # }
//! ```

use core::{error::Error, fmt};

use alloc::{collections::BTreeSet, format};

use io_free::io::Io;
use io_fs::FsAsk;
use log::debug;

use crate::{
    coroutine::{MaildirFsError, MaildirIo, at, dir_entries},
    path::MaildirPath,
    store::MaildirStore,
};

/// Failure causes of [`maildir_delete`].
#[derive(Clone, Debug)]
pub enum MaildirDeleteError {
    /// The name resolves to the store root, outside it or onto a
    /// subdirectory.
    NotAFolder(MaildirPath),
    /// The store root could not be read, or a directory removed.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirDeleteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAFolder(name) => write!(
                f,
                "Maildir delete failed: `{name}` names no folder below the store root"
            ),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirDeleteError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirFsError> for MaildirDeleteError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Recursively removes the Maildir `name` resolves to under `store`. On
/// Maildir++ every `.<name>.*` entry of the root holding its children
/// goes too, as the fs removal takes them along, after the root is read.
///
/// A name [`MaildirStore::names_folder`] rejects is refused before any
/// request, nothing removed.
pub async fn maildir_delete<V: MaildirIo>(
    io: Io<V>,
    store: &MaildirStore,
    name: &MaildirPath,
) -> Result<(), MaildirDeleteError> {
    if !store.names_folder(name) {
        return Err(MaildirDeleteError::NotAFolder(name.clone()));
    }

    let path = store.resolve(name);
    let mut paths = BTreeSet::new();

    if store.maildirpp {
        let prefix = format!("{path}.");
        let entries = dir_entries(io, &store.root).await?;
        let children = entries
            .into_iter()
            .map(|entry| store.root.join(&entry.name));
        paths.extend(children.filter(|child| child.as_str().starts_with(&prefix)));
    }

    paths.insert(path);

    for path in paths {
        io.dir_remove(path.as_str(), true)
            .await
            .map_err(at(&path))?;
    }

    debug!("deleted maildir");
    Ok(())
}
