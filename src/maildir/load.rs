//! I/O-free coroutine opening an existing Maildir of a store.
//!
//! # Example
//!
//! ```rust,no_run
//! use io_maildir::client::{MaildirClient, MaildirClientStd};
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//! let maildir = client.maildir_load("inbox").unwrap();
//!
//! println!("{}", maildir.path());
//! ```

use core::{error::Error, fmt};

use io_free::{
    fs::{FsError, FsKind},
    io::Io,
};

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

#[cfg(test)]
mod tests {
    use io_free::fs::Fs;

    use crate::{coroutine::script::*, maildir::load::*};

    const IO: Io<Fs> = Io::new();

    fn store() -> MaildirStore {
        MaildirStore {
            root: MaildirFsPath::from("root"),
            maildirpp: false,
            separator: ';',
        }
    }

    #[test]
    fn a_maildir_loads_with_the_separator_of_its_store() {
        let files = [
            ("root/A/cur", FsKind::Dir),
            ("root/A/new", FsKind::Dir),
            ("root/A/tmp", FsKind::Dir),
        ];
        let name = MaildirPath::from("A");

        let run = tree(maildir_load(IO, &store(), &name), &[&files]);
        let maildir = run.output.unwrap();
        assert_eq!(maildir.path().as_str(), "root/A");
        assert_eq!(maildir.separator, ';');
    }

    #[test]
    fn a_subdirectory_that_cannot_be_searched_is_no_missing_one() {
        let name = MaildirPath::from("A");
        let steps = [
            Ask::meta("root/A").then(Reply::Kind(FsKind::Dir)),
            Ask::meta("root/A/cur").fail(FsError::PermissionDenied),
        ];

        let err = script(maildir_load(IO, &store(), &name), &steps).unwrap_err();
        let MaildirLoadError::Fs(err) = err else {
            panic!("expected a filesystem error, got {err:?}");
        };
        assert_eq!(err.path.as_str(), "root/A/cur");

        let steps = [
            Ask::meta("root/A").then(Reply::Kind(FsKind::Dir)),
            Ask::meta("root/A/cur").fail(FsError::NotFound),
        ];
        let err = script(maildir_load(IO, &store(), &name), &steps).unwrap_err();
        assert!(
            matches!(err, MaildirLoadError::MissingSubdir(CUR, _)),
            "{err}"
        );
    }
}
