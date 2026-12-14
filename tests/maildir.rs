//! # Maildirs
//!
//! Each Maildir coroutine, driven by hand.

extern crate alloc;

mod scripted;

mod create {
    use alloc::vec::Vec;

    use io_free::io::Io;
    use io_fs::{Fs, FsError};
    use io_maildir::{
        maildir::create::*,
        path::{MaildirFsPath, MaildirPath},
        store::MaildirStore,
    };

    use crate::scripted::*;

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

mod delete {
    use alloc::vec::Vec;

    use io_free::io::Io;
    use io_fs::{Fs, path::FsKind};
    use io_maildir::{
        maildir::delete::*,
        path::{MaildirFsPath, MaildirPath},
        store::MaildirStore,
    };

    use crate::scripted::*;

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

mod list {
    use alloc::vec::Vec;

    use io_free::io::Io;
    use io_fs::{
        Fs, FsError,
        dir::FsDirEntry,
        path::FsKind::{self, Dir},
    };
    use io_maildir::{
        maildir::{CUR, NEW, TMP, list::*},
        path::MaildirFsPath,
        store::MaildirStore,
    };

    use crate::scripted::*;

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

mod load {
    use io_free::io::Io;
    use io_fs::{Fs, FsError, path::FsKind};
    use io_maildir::{
        maildir::{CUR, load::*},
        path::{MaildirFsPath, MaildirPath},
        store::MaildirStore,
    };

    use crate::scripted::*;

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

    #[test]
    fn loading_a_reserved_name_or_a_path_leaving_the_root_is_refused() {
        for name in ["new", "cur", "tmp", "Work/tmp", "..", "Work/..", "."] {
            let name = MaildirPath::from(name);
            let err = script(maildir_load(IO, &store(), &name), &[]).unwrap_err();
            assert!(
                matches!(&err, MaildirLoadError::NotAFolder(path) if *path == name),
                "{err}"
            );
        }
    }
}

mod rename {
    use io_free::io::Io;
    use io_fs::{Fs, path::FsKind};
    use io_maildir::{
        maildir::rename::*,
        path::{MaildirFsPath, MaildirPath},
        store::MaildirStore,
    };

    use crate::scripted::*;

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
