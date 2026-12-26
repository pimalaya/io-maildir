//! # Maildir load
//!
//! I/O-free coroutine opening an existing Maildir of a store.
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
//! println!("{}", maildir.path());
//! # }
//! ```

use core::{error::Error, fmt};

use io_free::io::Io;
use io_fs::{FsAsk, FsError, path::FsKind};

use crate::{
    coroutine::{MaildirFsError, MaildirIo, at, is_kind},
    maildir::{CUR, Maildir, NEW, TMP},
    path::{MaildirFsPath, MaildirPath},
    store::MaildirStore,
};

/// Failure causes of [`maildir_load`].
#[derive(Clone, Debug)]
pub enum MaildirLoadError {
    /// The name resolves outside the store or onto a subdirectory.
    NotAFolder(MaildirPath),
    /// The resolved path is no directory.
    NotDir(MaildirFsPath),
    /// One of the cur/new/tmp subdirectories is missing.
    MissingSubdir(&'static str, MaildirFsPath),
    /// A subdirectory could not be read for another reason than its
    /// absence, such as a folder that cannot be searched.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAFolder(name) => write!(
                f,
                "Maildir load failed: `{name}` names neither the store root nor a folder below it"
            ),
            Self::NotDir(path) => write!(f, "path {path} is not a directory"),
            Self::MissingSubdir(subdir, path) => {
                write!(f, "missing {subdir}/ subdirectory at Maildir {path}")
            }
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirLoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirFsError> for MaildirLoadError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Opens the existing Maildir `name` resolves to under `store`, checking
/// its cur, new and tmp subdirectories; the Maildir carries the info
/// separator of the store.
///
/// A name [`MaildirStore::names_maildir`] rejects is refused before any
/// request. A subdirectory that cannot be read for another reason than
/// its absence (a folder that cannot be searched) fails with that
/// error, naming its path, not as a missing subdirectory.
pub async fn maildir_load<V: MaildirIo>(
    io: Io<V>,
    store: &MaildirStore,
    name: &MaildirPath,
) -> Result<Maildir, MaildirLoadError> {
    if !store.names_maildir(name) {
        return Err(MaildirLoadError::NotAFolder(name.clone()));
    }

    let root = store.resolve(name);

    if !is_kind(io, &root, FsKind::Dir).await? {
        return Err(MaildirLoadError::NotDir(root));
    }

    for subdir in [CUR, NEW, TMP] {
        let path = root.join(subdir);

        match io.path_meta(path.as_str()).await {
            Ok(meta) if meta.kind == FsKind::Dir => {}
            Ok(_) | Err(FsError::NotFound) => {
                return Err(MaildirLoadError::MissingSubdir(subdir, root));
            }
            Err(err) => return Err(at(&path)(err).into()),
        }
    }

    let mut maildir = Maildir::from_path(root);
    maildir.separator = store.separator;

    Ok(maildir)
}
