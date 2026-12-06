//! I/O-free coroutine creating a Maildir with its cur/new/tmp subdirs.
//!
//! # Example
//!
//! ```rust,no_run
//! use io_maildir::client::{MaildirClient, MaildirClientStd};
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//! client.maildir_create("inbox").unwrap();
//! ```

use core::{error::Error, fmt};

use alloc::collections::BTreeSet;

use io_free::io::Io;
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

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use io_free::fs::{Fs, FsError};

    use crate::{coroutine::script::*, maildir::create::*, path::MaildirFsPath};

    const IO: Io<Fs> = Io::new();

    fn fs_store() -> MaildirStore {
        MaildirStore {
            root: MaildirFsPath::from("root"),
            maildirpp: false,
            separator: ':',
        }
    }

    fn maildirpp_store() -> MaildirStore {
        MaildirStore {
            root: MaildirFsPath::from("root"),
            maildirpp: true,
            separator: ':',
        }
    }

    /// Creates `name` in `store`, telling the directories asked.
    fn create(store: &MaildirStore, name: &str) -> (Result<(), MaildirCreateError>, Vec<Ask>) {
        let name = MaildirPath::from(name);
        let run = tree(maildir_create(IO, store, &name), &[&[]]);
        (run.output, run.asks)
    }

    #[test]
    fn fs_creates_nested_subdirs() {
        let (out, asks) = create(&fs_store(), "inbox");
        out.unwrap();

        let expected = [
            "root/inbox",
            "root/inbox/cur",
            "root/inbox/new",
            "root/inbox/tmp",
        ];
        assert_eq!(asks, expected.map(Ask::dir_create));
    }

    #[test]
    fn maildirpp_flattens_logical_hierarchy_with_dots() {
        let (out, asks) = create(&maildirpp_store(), "Foo/Bar");
        out.unwrap();

        let expected = [
            "root/.Foo.Bar",
            "root/.Foo.Bar/cur",
            "root/.Foo.Bar/new",
            "root/.Foo.Bar/tmp",
        ];
        assert_eq!(asks, expected.map(Ask::dir_create));
    }

    #[test]
    fn empty_name_targets_store_root() {
        let (out, asks) = create(&fs_store(), "");
        out.unwrap();

        assert_eq!(asks[0], Ask::dir_create("root"));
        assert_eq!(asks[1], Ask::dir_create("root/cur"));
    }

    #[test]
    fn the_subdirectories_of_a_maildir_are_refused_in_the_fs_layout() {
        for name in ["cur", "new", "tmp", "Work/new", "tmp/Work"] {
            let (out, asks) = create(&fs_store(), name);
            let err = out.unwrap_err();
            assert!(matches!(err, MaildirCreateError::NotAFolder(_)), "{name}");
            assert!(asks.is_empty(), "{name}");

            let (out, asks) = create(&maildirpp_store(), name);
            out.unwrap();
            assert_eq!(asks.len(), 4, "{name}");
        }
    }

    #[test]
    fn paths_leaving_the_root_are_refused() {
        for name in [".", "./", "..", "Foo/..", "../Out"] {
            for store in [fs_store(), maildirpp_store()] {
                let (out, asks) = create(&store, name);
                let err = out.unwrap_err();
                assert!(matches!(err, MaildirCreateError::NotAFolder(_)), "{name}");
                assert!(asks.is_empty(), "{name}");
            }
        }
    }

    #[test]
    fn a_directory_failing_stops_the_creation_naming_it() {
        let name = MaildirPath::from("inbox");
        let steps = [
            Ask::dir_create("root/inbox").done(),
            Ask::dir_create("root/inbox/cur").fail(FsError::PermissionDenied),
        ];

        let err = script(maildir_create(IO, &fs_store(), &name), &steps).unwrap_err();
        let MaildirCreateError::Fs(err) = err else {
            panic!("expected a filesystem error, got {err:?}");
        };
        assert_eq!(err.path.as_str(), "root/inbox/cur");
    }
}
