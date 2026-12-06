//! I/O-free coroutine renaming a Maildir directory.
//!
//! # Example
//!
//! ```rust,no_run
//! use io_maildir::client::{MaildirClient, MaildirClientStd};
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//! client.maildir_rename("inbox", "archive").unwrap();
//! ```

use core::{error::Error, fmt};

use alloc::{collections::BTreeSet, format, vec::Vec};

use io_free::io::Io;
use log::debug;

use crate::{
    coroutine::{MaildirFsError, MaildirIo, dir_entries, rename},
    path::{MaildirFsPath, MaildirPath},
    store::MaildirStore,
};

/// Failure causes of [`maildir_rename`].
#[derive(Clone, Debug)]
pub enum MaildirRenameError {
    /// A name resolves to the store root, outside it or onto a
    /// subdirectory.
    NotAFolder(MaildirPath),
    /// A Maildir++ folder the rename would land on already exists.
    TargetExists(MaildirFsPath),
    /// The store root could not be read, or a folder renamed.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirRenameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAFolder(name) => write!(
                f,
                "Maildir rename failed: `{name}` names no folder below the store root"
            ),
            Self::TargetExists(path) => write!(f, "Maildir rename failed: {path} already exists"),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirRenameError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirFsError> for MaildirRenameError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Renames the Maildir `from` to `to`, both logical mailbox paths
/// resolved through `store`. Crossing parents is fine in either layout:
/// fs moves the directory tree, Maildir++ renames the flat dotted entry
/// and every `.<from>.*` entry of the root holding its children, as the
/// fs move takes them along, after the root is read.
///
/// A name [`MaildirStore::names_folder`] rejects is refused before any
/// request, nothing renamed.
pub async fn maildir_rename<V: MaildirIo>(
    io: Io<V>,
    store: &MaildirStore,
    from: &MaildirPath,
    to: &MaildirPath,
) -> Result<(), MaildirRenameError> {
    let mut names = [from, to].into_iter();
    if let Some(name) = names.find(|name| !store.names_folder(name)) {
        return Err(MaildirRenameError::NotAFolder(name.clone()));
    }

    let from = store.resolve(from);
    let to = store.resolve(to);

    let pairs = if store.maildirpp {
        let entries = dir_entries(io, &store.root).await?;
        let names = entries
            .into_iter()
            .map(|entry| store.root.join(&entry.name));
        maildirpp_pairs(from, to, &names.collect())?
    } else {
        vec![(from, to)]
    };

    for (from, to) in &pairs {
        rename(io, from, to).await?;
    }

    debug!("renamed maildir");
    Ok(())
}

/// The renames a Maildir++ rename of `from` to `to` makes: `from` itself
/// then every entry of `names`, the root's, named `<from>.*`.
///
/// Refuses a rename landing on an existing entry, so no folder is merged
/// into another.
fn maildirpp_pairs(
    from: MaildirFsPath,
    to: MaildirFsPath,
    names: &BTreeSet<MaildirFsPath>,
) -> Result<Vec<(MaildirFsPath, MaildirFsPath)>, MaildirRenameError> {
    let prefix = format!("{from}.");
    let mut pairs = vec![(from, to.clone())];

    for name in names {
        if let Some(rest) = name.as_str().strip_prefix(&prefix) {
            let target = MaildirFsPath::from(format!("{to}.{rest}"));
            pairs.push((name.clone(), target));
        }
    }

    if let Some((_, target)) = pairs.iter().find(|(_, target)| names.contains(target)) {
        return Err(MaildirRenameError::TargetExists(target.clone()));
    }

    Ok(pairs)
}

#[cfg(test)]
mod tests {
    use io_free::fs::{Fs, FsKind};

    use crate::{coroutine::script::*, maildir::rename::*};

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

    /// The step reading the store root, holding the directories `names`.
    fn root_read(names: &[&str]) -> Step {
        let names: Vec<_> = names.iter().map(|name| (*name, FsKind::Dir)).collect();
        Ask::dir_read("root").then(entries(&names))
    }

    fn rename_in(
        store: &MaildirStore,
        from: &str,
        to: &str,
        steps: &[Step],
    ) -> Result<(), MaildirRenameError> {
        let (from, to) = (MaildirPath::from(from), MaildirPath::from(to));
        script(maildir_rename(IO, store, &from, &to), steps)
    }

    #[test]
    fn fs_resolves_both_sides() {
        let steps = [Ask::rename("root/Old", "root/New").done()];
        rename_in(&fs_store(), "Old", "New", &steps).unwrap();
    }

    #[test]
    fn maildirpp_flattens_both_sides() {
        let steps = [
            root_read(&[".Foo.Bar", ".Other"]),
            Ask::rename("root/.Foo.Bar", "root/.Baz.Qux").done(),
        ];
        rename_in(&maildirpp_store(), "Foo/Bar", "Baz/Qux", &steps).unwrap();
    }

    #[test]
    fn maildirpp_renames_the_children_along() {
        let names = [
            ".Lists.rust",
            ".Lists.rust.Kaffee",
            ".Lists.rust.Kaffee.Deep",
            ".Lists.rustacean",
            "cur",
        ];
        let steps = [
            root_read(&names),
            Ask::rename("root/.Lists.rust", "root/.Lists.go").done(),
            Ask::rename("root/.Lists.rust.Kaffee", "root/.Lists.go.Kaffee").done(),
            Ask::rename("root/.Lists.rust.Kaffee.Deep", "root/.Lists.go.Kaffee.Deep").done(),
        ];
        rename_in(&maildirpp_store(), "Lists/rust", "Lists/go", &steps).unwrap();
    }

    #[test]
    fn maildirpp_refuses_a_child_landing_on_an_existing_folder() {
        let steps = [root_read(&[".A", ".A.Kid", ".B.Kid"])];
        let err = rename_in(&maildirpp_store(), "A", "B", &steps).unwrap_err();
        assert!(
            matches!(err, MaildirRenameError::TargetExists(path) if path.as_str() == "root/.B.Kid")
        );
    }

    #[test]
    fn the_root_and_paths_leaving_it_are_refused_on_either_side() {
        for (from, to) in [(".", "New"), ("", "New"), ("Old", "."), ("Old", "../x")] {
            for store in [fs_store(), maildirpp_store()] {
                let err = rename_in(&store, from, to, &[]).unwrap_err();
                assert!(matches!(err, MaildirRenameError::NotAFolder(_)), "{to}");
            }
        }
    }

    #[test]
    fn the_subdirectories_of_a_maildir_are_refused_in_the_fs_layout() {
        for (from, to) in [("cur", "Kept"), ("Work/tmp", "Kept"), ("Work", "new")] {
            let err = rename_in(&fs_store(), from, to, &[]).unwrap_err();
            assert!(matches!(err, MaildirRenameError::NotAFolder(_)), "{to}");

            let (from, to) = (MaildirPath::from(from), MaildirPath::from(to));
            let run = tree(maildir_rename(IO, &maildirpp_store(), &from, &to), &[&[]]);
            run.output.unwrap();
            assert_eq!(run.asks[0], Ask::dir_read("root"));
        }
    }
}
