//! I/O-free coroutine deleting a Maildir and all its contents.
//!
//! # Example
//!
//! ```rust,no_run
//! use io_maildir::client::{MaildirClient, MaildirClientStd};
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//! client.maildir_delete("inbox").unwrap();
//! ```

use core::{error::Error, fmt};

use alloc::{collections::BTreeSet, format};

use io_free::io::Io;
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

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use io_free::fs::{Fs, FsKind};

    use crate::{coroutine::script::*, maildir::delete::*, path::MaildirFsPath};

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

    #[test]
    fn fs_removes_resolved_path() {
        let name = MaildirPath::from("inbox");
        let steps = [Ask::dir_remove("root/inbox").done()];
        script(maildir_delete(IO, &fs_store(), &name), &steps).unwrap();
    }

    #[test]
    fn maildirpp_removes_dotted_flat_path() {
        let name = MaildirPath::from("Foo/Bar");
        let names = [".Foo.Bar", ".Foo.Bar.Kid", ".Foo.Barn", ".Foo"];
        let names: Vec<_> = names.into_iter().map(|name| (name, FsKind::Dir)).collect();
        let steps = [
            Ask::dir_read("root").then(entries(&names)),
            Ask::dir_remove("root/.Foo.Bar").done(),
            Ask::dir_remove("root/.Foo.Bar.Kid").done(),
        ];

        script(maildir_delete(IO, &maildirpp_store(), &name), &steps).unwrap();
    }

    #[test]
    fn the_root_and_paths_leaving_it_are_refused() {
        for name in ["", ".", "./", "..", "Foo/.."] {
            for store in [fs_store(), maildirpp_store()] {
                let name = MaildirPath::from(name);
                let err = script(maildir_delete(IO, &store, &name), &[]).unwrap_err();
                assert!(matches!(err, MaildirDeleteError::NotAFolder(_)), "{name}");
            }
        }
    }

    #[test]
    fn the_subdirectories_of_a_maildir_are_refused_in_the_fs_layout() {
        for name in ["cur", "new", "tmp", "Work/new", "tmp/Work"] {
            let name = MaildirPath::from(name);
            let err = script(maildir_delete(IO, &fs_store(), &name), &[]).unwrap_err();
            assert!(matches!(err, MaildirDeleteError::NotAFolder(_)), "{name}");

            let run = tree(maildir_delete(IO, &maildirpp_store(), &name), &[&[]]);
            run.output.unwrap();
            assert_eq!(run.asks[0], Ask::dir_read("root"), "{name}");
        }
    }
}
