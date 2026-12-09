//! # Dovecot keywords
//!
//! The dovecot-keywords table: its text format, and the load and store
//! coroutines run on the scripted host.

extern crate alloc;

mod scripted;

mod load {
    use io_free::{fs::path::FsKind, io::Io};
    use io_maildir::{dovecot::load::*, maildir::Maildir};

    use crate::scripted::*;

    const IO: Io<io_free::fs::Fs> = Io::new();

    fn maildir() -> Maildir {
        Maildir::from_path("root")
    }

    #[test]
    fn missing_file_returns_empty_table() {
        let maildir = maildir();
        let steps = [Ask::meta("root/dovecot-keywords").fail(io_free::fs::FsError::NotFound)];
        let table = script(maildir_dovecot_load(IO, &maildir), &steps).unwrap();
        assert!(table.is_empty());
    }

    #[test]
    fn present_file_returns_parsed_table() {
        let maildir = maildir();
        let steps = [
            Ask::meta("root/dovecot-keywords").then(Reply::Kind(FsKind::File)),
            Ask::file_read("root/dovecot-keywords")
                .then(Reply::Bytes(b"0 Project\n1 Work\n".into())),
        ];
        let table = script(maildir_dovecot_load(IO, &maildir), &steps).unwrap();
        assert_eq!(table.len(), 2);
    }
}

mod store {
    use core::fmt;

    use alloc::{collections::BTreeMap, vec::Vec};

    use io_free::{
        fs::{Fs, FsError, path::FsKind},
        io::Io,
    };
    use io_maildir::{coroutine::MaildirFsError, dovecot::store::*, maildir::Maildir};

    use crate::scripted::*;

    const IO: Io<Fs> = Io::new();

    fn maildir() -> Maildir {
        Maildir::from_path("root")
    }

    fn table(slots: &[(char, &str)]) -> BTreeMap<char, String> {
        let slots = slots.iter();
        slots
            .map(|(letter, name)| (*letter, String::from(*name)))
            .collect()
    }

    /// Stores `table` over a keyword file holding `file`, returning the
    /// filesystem steps asked for and the bytes written.
    fn store(
        table: &BTreeMap<char, String>,
        file: Option<&[u8]>,
    ) -> Result<(Vec<&'static str>, Vec<u8>), MaildirDovecotStoreError> {
        let keywords = "root/dovecot-keywords";
        let tmp = "root/tmp/1.#4M2P3.host";
        let mut steps = Vec::new();
        let mut written = Vec::new();

        let maildir = maildir();
        let unique = unique();
        let coroutine = maildir_dovecot_store(IO, &maildir, table, &unique);

        let run = host(coroutine, |ask| match ask {
            Ask::Meta(path) => {
                assert_eq!(path, keywords);
                steps.push("exists");
                match file {
                    Some(_) => Reply::Kind(FsKind::File),
                    None => Reply::Fail(FsError::NotFound),
                }
            }
            Ask::FileRead(path) => {
                assert_eq!(path, keywords);
                steps.push("read");
                Reply::Bytes(file.unwrap().into())
            }
            Ask::FileCreate(path) => {
                assert_eq!(path, tmp);
                steps.push("create");
                Reply::Done
            }
            Ask::FileWrite(path, bytes) => {
                assert_eq!(path, tmp);
                steps.push("write");
                written = bytes.clone();
                Reply::Done
            }
            Ask::FileSync(path) => {
                assert_eq!(path, tmp);
                steps.push("sync file");
                Reply::Done
            }
            Ask::Rename(from, to) => {
                assert_eq!((from.as_str(), to.as_str()), (tmp, keywords));
                steps.push("rename");
                Reply::Done
            }
            Ask::DirSync(path) => {
                assert_eq!(path, "root");
                steps.push("sync dir");
                Reply::Done
            }
            ask => panic!("unexpected {ask:?}"),
        });

        run.output.map(|()| (steps, written))
    }

    #[test]
    fn the_file_is_replaced_through_tmp_and_synced() {
        let table = table(&[('a', "$Junk"), ('b', "Work")]);
        let (steps, written) = store(&table, Some(b"0 $Junk\n")).unwrap();

        let expected = [
            "exists",
            "read",
            "create",
            "write",
            "sync file",
            "rename",
            "sync dir",
        ];
        assert_eq!(steps, expected);
        assert_eq!(written, b"0 $Junk\n1 Work\n");
    }

    #[test]
    fn a_missing_file_is_written_from_the_table() {
        let (steps, written) = store(&table(&[('a', "Project")]), None).unwrap();

        assert_eq!(
            steps,
            [
                "exists",
                "create",
                "write",
                "sync file",
                "rename",
                "sync dir"
            ]
        );
        assert_eq!(written, b"0 Project\n");
    }

    #[test]
    fn the_lines_beyond_the_letters_are_kept_in_place() {
        let table = table(&[('a', "$Junk"), ('c', "Work")]);
        let file = b"30 Far\n0 $Junk\n\n1 Dropped\n26 Beyond\n";
        let (_, written) = store(&table, Some(file)).unwrap();

        assert_eq!(written, b"30 Far\n0 $Junk\n26 Beyond\n2 Work\n");
    }

    #[test]
    fn a_file_that_does_not_parse_is_left_alone() {
        let table = table(&[('a', "$Junk"), ('b', "Work")]);
        let files: [&[u8]; 4] = [b"0 $Junk\nnot a slot\n", b"0 \xff\n", b"0\n", b"-1 x\n"];

        for file in files {
            let err = store(&table, Some(file)).unwrap_err();
            assert!(matches!(err, MaildirDovecotStoreError::Malformed(_)));
        }
    }

    #[test]
    fn a_tmp_gone_is_created_before_the_file_is_written() {
        let keywords = "root/dovecot-keywords";
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::meta(keywords).fail(FsError::NotFound),
            Ask::file_create(tmp).fail(FsError::NotFound),
            Ask::dir_create("root/tmp").done(),
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"0 Work\n").done(),
            Ask::file_sync(tmp).done(),
            Ask::rename(tmp, keywords).done(),
            Ask::dir_sync("root").done(),
        ];

        let maildir = maildir();
        let unique = unique();
        let table = table(&[('a', "Work")]);
        let coroutine = maildir_dovecot_store(IO, &maildir, &table, &unique);
        script(coroutine, &steps).unwrap();
    }

    /// Stores the keyword `Work` over no keyword file, answered `steps`
    /// once the file is found missing.
    fn store_work(steps: &[Step]) -> MaildirFsError {
        let mut all = vec![Ask::meta("root/dovecot-keywords").fail(FsError::NotFound)];
        all.extend_from_slice(steps);

        let maildir = maildir();
        let unique = unique();
        let table = table(&[('a', "Work")]);
        let coroutine = maildir_dovecot_store(IO, &maildir, &table, &unique);

        match script(coroutine, &all).unwrap_err() {
            MaildirDovecotStoreError::Fs(err) => err,
            err => panic!("expected a filesystem error, got {err:?}"),
        }
    }

    #[test]
    fn a_sync_failing_removes_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"0 Work\n").done(),
            Ask::file_sync(tmp).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).done(),
        ];

        let err = store_work(&steps);
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_rename_failing_removes_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"0 Work\n").done(),
            Ask::file_sync(tmp).done(),
            Ask::rename(tmp, "root/dovecot-keywords").fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).done(),
        ];

        let err = store_work(&steps);
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_tmp_file_that_cannot_be_removed_keeps_the_error_of_the_store() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let sync = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"0 Work\n").done(),
            Ask::file_sync(tmp).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).fail(FsError::failed(fmt::Error)),
        ];
        let rename = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"0 Work\n").done(),
            Ask::file_sync(tmp).done(),
            Ask::rename(tmp, "root/dovecot-keywords").fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).fail(FsError::failed(fmt::Error)),
        ];

        for steps in [&sync[..], &rename[..]] {
            let err = store_work(steps);
            assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
            assert_eq!(err.path.as_str(), tmp);
        }
    }

    #[test]
    fn an_interrupted_read_writes_nothing() {
        let maildir = maildir();
        let unique = unique();
        let table = table(&[('a', "Work")]);
        let steps = [Ask::meta("root/dovecot-keywords").fail(FsError::Interrupted)];

        let coroutine = maildir_dovecot_store(IO, &maildir, &table, &unique);
        let err = script(coroutine, &steps).unwrap_err();
        assert!(matches!(err, MaildirDovecotStoreError::Fs(err) if err.is_interrupted()));
    }
}

mod utils {
    use alloc::collections::BTreeMap;

    use io_maildir::dovecot::utils::*;

    #[test]
    fn parse_dovecot_table_basic() {
        let text = "0 Important\n1 Work\n2 Personal\n";
        let table = parse_dovecot_keywords(text);
        assert_eq!(table.get(&'a'), Some(&"Important".to_string()));
        assert_eq!(table.get(&'b'), Some(&"Work".to_string()));
        assert_eq!(table.get(&'c'), Some(&"Personal".to_string()));
    }

    #[test]
    fn parse_dovecot_table_with_gaps() {
        let text = "0 Important\n\n3 Work\n";
        let table = parse_dovecot_keywords(text);
        assert_eq!(table.get(&'a'), Some(&"Important".to_string()));
        assert_eq!(table.get(&'d'), Some(&"Work".to_string()));
        assert!(!table.contains_key(&'b'));
    }

    #[test]
    fn parse_dovecot_table_drops_overflow() {
        let text = "26 ShouldBeIgnored\n0 Ok\n";
        let table = parse_dovecot_keywords(text);
        assert_eq!(table.get(&'a'), Some(&"Ok".to_string()));
        assert_eq!(table.len(), 1);
    }

    #[test]
    fn serialize_dovecot_table_deterministic() {
        let mut table = BTreeMap::new();
        table.insert('b', "Work".to_string());
        table.insert('a', "Important".to_string());
        assert_eq!(serialize_dovecot_keywords(&table), "0 Important\n1 Work\n");
    }

    #[test]
    fn allocate_returns_existing_slot() {
        let mut table = BTreeMap::new();
        table.insert('a', "Work".to_string());
        assert_eq!(allocate_keyword_slot(&mut table, "Work"), Some('a'));
        assert_eq!(table.len(), 1);
    }

    #[test]
    fn a_name_is_found_whatever_its_case() {
        let mut table = BTreeMap::new();
        table.insert('a', "$Forwarded".to_string());

        assert_eq!(keyword_slot(&table, "$forwarded"), Some('a'));
        assert_eq!(allocate_keyword_slot(&mut table, "$FORWARDED"), Some('a'));
        assert_eq!(table.len(), 1);
    }

    #[test]
    fn allocate_picks_lowest_free_slot() {
        let mut table = BTreeMap::new();
        table.insert('a', "Work".to_string());
        table.insert('c', "Personal".to_string());
        assert_eq!(allocate_keyword_slot(&mut table, "New"), Some('b'));
    }

    #[test]
    fn allocate_refuses_a_keyword_that_would_not_read_back() {
        let mut table = BTreeMap::new();
        table.insert('a', "Work".to_string());

        for keyword in [
            "", " ", " x", "x ", "x\n0 y", "x\r\ny", "x\ty", "x\0", "x\u{85}y",
        ] {
            assert_eq!(allocate_keyword_slot(&mut table, keyword), None);
        }

        assert_eq!(serialize_dovecot_keywords(&table), "0 Work\n");
        assert_eq!(allocate_keyword_slot(&mut table, "Project X"), Some('b'));
    }

    #[test]
    fn allocate_returns_the_slot_of_a_name_the_file_already_holds() {
        let mut table = parse_dovecot_keywords("0 odd\tname\n");
        assert_eq!(allocate_keyword_slot(&mut table, "odd\tname"), Some('a'));
    }

    #[test]
    fn serialize_skips_a_name_holding_a_line_break() {
        let mut table = BTreeMap::new();
        table.insert('a', "x\n0 y".to_string());
        table.insert('b', "Work".to_string());
        assert_eq!(serialize_dovecot_keywords(&table), "1 Work\n");
    }

    #[test]
    fn allocate_returns_none_when_full() {
        let mut table = BTreeMap::new();
        for n in 0..26 {
            table.insert((b'a' + n) as char, format!("k{n}"));
        }
        assert_eq!(allocate_keyword_slot(&mut table, "extra"), None);
    }
}
