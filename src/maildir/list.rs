//! I/O-free coroutine listing every Maildir reachable from a store's
//! root.
//!
//! # Example
//!
//! ```rust,no_run
//! use io_maildir::client::{MaildirClient, MaildirClientStd};
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//!
//! for maildir in client.maildir_list().unwrap().maildirs {
//!     println!("{}", maildir.path());
//! }
//! ```

use core::{error::Error, fmt};

use alloc::{collections::BTreeSet, string::String, vec::Vec};

use io_free::{
    fs::{FsDirEntry, FsError, FsKind},
    io::Io,
};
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

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use io_free::fs::{Fs, FsError, FsKind::Dir};

    use crate::{coroutine::script::*, maildir::list::*};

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

    /// The cur, new and tmp directories of each folder.
    fn maildirs(folders: &[&'static str]) -> Vec<(&'static str, FsKind)> {
        let subdirs = folders.iter().flat_map(|folder| {
            let subdirs = [CUR, NEW, TMP].map(|subdir| format!("{folder}/{subdir}"));
            subdirs.map(|path| (&*path.leak(), Dir))
        });
        subdirs.collect()
    }

    /// Lists `store` over `tree`, telling the Maildirs found and the
    /// requests asked.
    fn list(store: &MaildirStore, files: &[(&str, FsKind)]) -> (Vec<String>, Vec<Ask>) {
        let run = tree(maildir_list(IO, store), &[files]);
        let listing = run.output.unwrap();
        let maildirs = listing.maildirs.iter();
        let paths = maildirs.map(|maildir| maildir.path().as_str().into());
        (paths.collect(), run.asks)
    }

    #[test]
    fn empty_root_returns_empty() {
        let (found, asks) = list(&fs_store(), &[]);
        assert!(found.is_empty());
        assert_eq!(
            asks,
            [Ask::Canonicalize("root".into()), Ask::dir_read("root")]
        );
    }

    #[test]
    fn root_is_a_maildir_returns_root() {
        let (found, _) = list(&fs_store(), &maildirs(&["root"]));
        assert_eq!(found, ["root"]);
    }

    #[test]
    fn fs_recurses_into_nested_subfolders() {
        let tree = maildirs(&["root", "root/Foo", "root/Foo/Bar"]);
        let (found, asks) = list(&fs_store(), &tree);
        assert_eq!(found, ["root", "root/Foo", "root/Foo/Bar"]);

        let reads = asks
            .into_iter()
            .filter(|ask| matches!(ask, Ask::DirRead(_)));
        let expected = ["root", "root/Foo", "root/Foo/Bar"].map(Ask::dir_read);
        assert_eq!(reads.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn fs_skips_dotted_children() {
        let (found, asks) = list(&fs_store(), &maildirs(&["root/.Hidden", "root/Sent"]));
        assert_eq!(found, ["root/Sent"]);
        assert!(
            !asks
                .iter()
                .any(|ask| format!("{ask:?}").contains(".Hidden"))
        );
    }

    #[test]
    fn fs_reads_only_the_children_that_are_directories() {
        let tree = [
            ("root/Foo/cur", Dir),
            ("root/dovecot-uidlist", FsKind::File),
        ];
        let (_, asks) = list(&fs_store(), &tree);
        assert!(asks.contains(&Ask::dir_read("root/Foo")));
        assert!(!asks.contains(&Ask::dir_read("root/dovecot-uidlist")));
    }

    #[test]
    fn maildirpp_keeps_only_dotted_children_no_recursion() {
        let tree = maildirs(&["root", "root/.Sent", "root/Other"]);
        let (found, asks) = list(&maildirpp_store(), &tree);
        assert_eq!(found, ["root", "root/.Sent"]);
        assert!(asks.contains(&Ask::meta("root/.Sent/cur")));
        assert!(!asks.contains(&Ask::dir_read("root/.Sent")));
        assert!(!asks.iter().any(|ask| format!("{ask:?}").contains("Other")));
    }

    #[test]
    fn cur_new_tmp_are_not_candidates() {
        let tree = maildirs(&["root", "root/cur/Foo", "root/new/Foo", "root/tmp/Foo"]);
        let (found, asks) = list(&fs_store(), &tree);
        assert_eq!(found, ["root"]);
        assert_eq!(asks.len(), 2);
    }

    #[test]
    fn an_unreadable_folder_is_returned_and_probed() {
        let store = fs_store();
        let canonical = |path: &str| Ask::Canonicalize(path.into()).then(Reply::Path(path.into()));
        let steps = [
            canonical("root"),
            Ask::dir_read("root").then(entries(&[("A", Dir), ("Locked", Dir)])),
            canonical("root/A"),
            Ask::dir_read("root/A").then(entries(&[("cur", Dir), ("new", Dir), ("tmp", Dir)])),
            canonical("root/Locked"),
            Ask::dir_read("root/Locked").fail(FsError::PermissionDenied),
            Ask::meta("root/Locked/cur").fail(FsError::PermissionDenied),
        ];

        let listing = script(maildir_list(IO, &store), &steps).unwrap();
        let found: Vec<_> = listing.maildirs.iter().map(|m| m.path().as_str()).collect();
        assert_eq!(found, ["root/A"]);
        assert_eq!(listing.unreadable.len(), 1);
        assert_eq!(listing.unreadable[0].path.as_str(), "root/Locked");
    }

    #[test]
    fn a_link_to_a_folder_reached_is_skipped() {
        let store = fs_store();
        let canonical =
            |path: &str, to: &str| Ask::Canonicalize(path.into()).then(Reply::Path(to.into()));
        let link = FsDirEntry {
            name: "Loop".into(),
            kind: Dir,
            link: true,
        };
        let steps = [
            canonical("root", "/abs/root"),
            Ask::dir_read("root").then(Reply::Entries(vec![link])),
            canonical("root/Loop", "/abs/root"),
        ];

        let listing = script(maildir_list(IO, &store), &steps).unwrap();
        assert!(listing.maildirs.is_empty());
        assert!(listing.unreadable.is_empty());
    }

    #[test]
    fn a_folder_gone_when_read_is_no_failure() {
        let store = fs_store();
        let steps = [
            Ask::Canonicalize("root".into()).fail(FsError::NotFound),
            Ask::dir_read("root").fail(FsError::NotFound),
        ];

        let listing = script(maildir_list(IO, &store), &steps).unwrap();
        assert!(listing.maildirs.is_empty());
        assert!(listing.unreadable.is_empty());
    }

    #[test]
    fn an_interruption_ends_the_walk() {
        let store = fs_store();
        let steps = [Ask::Canonicalize("root".into()).fail(FsError::Interrupted)];

        let err = script(maildir_list(IO, &store), &steps).unwrap_err();
        let MaildirListError::Fs(err) = err;
        assert!(err.is_interrupted());
    }
}
