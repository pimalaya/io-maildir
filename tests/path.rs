//! # Paths and stores
//!
//! Store-relative and filesystem paths, and how a store resolves one into
//! the other.

extern crate alloc;

mod path {
    use alloc::vec::Vec;

    use io_maildir::path::{MaildirFsPath, MaildirPath};

    #[test]
    fn maildir_path_components_skips_empties() {
        let p = MaildirPath::from("/Foo//Bar/");
        let parts: Vec<&str> = p.components().collect();
        assert_eq!(parts, ["Foo", "Bar"]);
    }

    #[test]
    fn maildir_path_empty_is_root() {
        assert!(MaildirPath::default().is_empty());
        assert!(MaildirPath::from("").is_empty());
        assert!(!MaildirPath::from("Foo").is_empty());
    }

    #[test]
    fn only_a_path_below_the_root_names_a_folder() {
        assert!(MaildirPath::from("Foo").names_folder());
        assert!(MaildirPath::from("Foo/Bar/").names_folder());

        for path in ["", "/", ".", "./", "..", "Foo/..", "./Foo", "a/../.."] {
            assert!(!MaildirPath::from(path).names_folder(), "{path}");
        }
    }

    #[test]
    fn join_inserts_separator() {
        let p = MaildirFsPath::new("a");
        assert_eq!(p.join("b").as_str(), "a/b");
    }

    #[test]
    fn join_on_empty_skips_separator() {
        let p = MaildirFsPath::default();
        assert_eq!(p.join("a").as_str(), "a");
    }

    #[test]
    fn join_normalises_trailing_separator() {
        let p = MaildirFsPath::new("a/");
        assert_eq!(p.join("b").as_str(), "a/b");
    }

    #[test]
    fn file_name_returns_last_segment() {
        assert_eq!(MaildirFsPath::new("a/b/c").file_name(), Some("c"));
        assert_eq!(MaildirFsPath::new("c").file_name(), Some("c"));
        assert_eq!(MaildirFsPath::default().file_name(), None);
        assert_eq!(MaildirFsPath::new("a/").file_name(), None);
    }

    #[test]
    fn parent_returns_path_without_last_segment() {
        assert_eq!(MaildirFsPath::new("a/b/c").parent(), Some("a/b"));
        assert_eq!(MaildirFsPath::new("a").parent(), None);
    }

    #[test]
    fn with_file_name_replaces_last_segment() {
        let p = MaildirFsPath::new("a/b/c");
        assert_eq!(p.with_file_name("d").as_str(), "a/b/d");

        let p = MaildirFsPath::new("a");
        assert_eq!(p.with_file_name("z").as_str(), "z");
    }

    #[test]
    fn strip_prefix_removes_leading_separator() {
        let p = MaildirFsPath::new("root/sub/leaf");
        let root = MaildirFsPath::new("root");
        assert_eq!(p.strip_prefix(&root), Some("sub/leaf"));
    }

    #[test]
    fn components_skips_empties() {
        let p = MaildirFsPath::new("/a//b/");
        let parts: Vec<&str> = p.components().collect();
        assert_eq!(parts, ["a", "b"]);
    }
}

mod store {
    use io_maildir::{
        path::{MaildirFsPath, MaildirPath},
        store::MaildirStore,
    };

    #[test]
    fn resolve_fs_empty_is_root() {
        let store = MaildirStore {
            root: MaildirFsPath::from("/tmp/m"),
            maildirpp: false,
            separator: ':',
        };
        assert_eq!(store.resolve(&MaildirPath::default()).as_str(), "/tmp/m");
    }

    #[test]
    fn resolve_fs_nested() {
        let store = MaildirStore {
            root: MaildirFsPath::from("/tmp/m"),
            maildirpp: false,
            separator: ':',
        };
        assert_eq!(
            store.resolve(&MaildirPath::from("Foo/Bar")).as_str(),
            "/tmp/m/Foo/Bar"
        );
    }

    #[test]
    fn resolve_maildirpp_flat_dotted() {
        let store = MaildirStore {
            root: MaildirFsPath::from("/tmp/m"),
            maildirpp: true,
            separator: ':',
        };
        assert_eq!(
            store.resolve(&MaildirPath::from("Foo/Bar")).as_str(),
            "/tmp/m/.Foo.Bar"
        );
    }

    #[test]
    fn resolve_maildirpp_empty_is_root() {
        let store = MaildirStore {
            root: MaildirFsPath::from("/tmp/m"),
            maildirpp: true,
            separator: ':',
        };
        assert_eq!(store.resolve(&MaildirPath::default()).as_str(), "/tmp/m");
    }

    #[test]
    fn only_the_fs_layout_reserves_the_subdirectory_names() {
        let mut store = MaildirStore {
            root: MaildirFsPath::from("/tmp/m"),
            maildirpp: false,
            separator: ':',
        };

        for path in ["cur", "new", "tmp", "Foo/cur", "new/Foo", "", "..", "Foo/."] {
            assert!(!store.names_folder(&MaildirPath::from(path)), "{path}");
        }
        for path in ["Foo", "Foo/Bar", "New", "current", "Foo/tmp2"] {
            assert!(store.names_folder(&MaildirPath::from(path)), "{path}");
        }

        store.maildirpp = true;

        for path in ["cur", "new", "tmp", "Foo/cur", "new/Foo"] {
            assert!(store.names_folder(&MaildirPath::from(path)), "{path}");
        }
        for path in ["", "..", "Foo/."] {
            assert!(!store.names_folder(&MaildirPath::from(path)), "{path}");
        }
    }

    #[test]
    fn a_store_off_the_colon_takes_no_backslash_in_a_folder_name() {
        let mut store = MaildirStore::default();

        for path in ["Foo\\cur", "..\\Foo", "Foo/Bar\\Baz"] {
            assert!(store.names_folder(&MaildirPath::from(path)), "{path}");
        }

        store.separator = ';';

        for path in ["Foo\\cur", "..\\Foo", "Foo/Bar\\Baz"] {
            assert!(!store.names_folder(&MaildirPath::from(path)), "{path}");
        }
        assert!(store.names_folder(&MaildirPath::from("Foo/Bar")));
    }

    #[test]
    fn the_root_and_the_folders_below_it_are_maildirs() {
        for maildirpp in [false, true] {
            let store = MaildirStore {
                maildirpp,
                ..Default::default()
            };

            for path in ["", "/", "Foo"] {
                assert!(store.names_maildir(&MaildirPath::from(path)), "{path}");
            }
            for path in [".", "..", "Foo/.."] {
                assert!(!store.names_maildir(&MaildirPath::from(path)), "{path}");
            }
        }
    }

    #[test]
    fn relative_fs_round_trip() {
        let store = MaildirStore {
            root: MaildirFsPath::from("/tmp/m"),
            maildirpp: false,
            separator: ':',
        };
        let logical = MaildirPath::from("Foo/Bar");
        let fs = store.resolve(&logical);
        assert_eq!(store.relative(&fs), Some(logical));
    }

    #[test]
    fn relative_maildirpp_round_trip() {
        let store = MaildirStore {
            root: MaildirFsPath::from("/tmp/m"),
            maildirpp: true,
            separator: ':',
        };
        let logical = MaildirPath::from("Foo/Bar");
        let fs = store.resolve(&logical);
        assert_eq!(store.relative(&fs), Some(logical));
    }

    #[test]
    fn relative_outside_store_is_none() {
        let store = MaildirStore {
            root: MaildirFsPath::from("/tmp/m"),
            maildirpp: false,
            separator: ':',
        };
        assert_eq!(store.relative(&MaildirFsPath::from("/other/path")), None);
    }
}
