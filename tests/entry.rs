//! # Entries
//!
//! Each entry coroutine run on the scripted host, and the keyword headers
//! an entry carries.

extern crate alloc;

mod scripted;

#[cfg(feature = "std")]
mod unique {
    use io_maildir::entry::MaildirUnique;

    #[test]
    fn two_draws_never_share_a_counter() {
        let first = MaildirUnique::draw();
        let second = MaildirUnique::draw();

        assert_ne!(first.counter, second.counter);
        assert_eq!(first.pid, second.pid);
    }
}

mod copy {
    use core::fmt;

    use alloc::vec::Vec;

    use io_free::{
        fs::{Fs, FsError, path::FsKind},
        io::Io,
    };
    use io_maildir::{entry::copy::*, maildir::Maildir, options::MaildirOptions};

    use crate::scripted::*;

    const IO: Io<Fs> = Io::new();

    fn source() -> Maildir {
        Maildir::from_path("root/src")
    }

    fn target() -> Maildir {
        Maildir::from_path("root/dst")
    }

    /// The steps locating the entry `id` of `root/src` at `path` in
    /// `cur/`.
    fn locate(id: &str, path: &str) -> Vec<Step> {
        let probes =
            ["new", "tmp", "cur"].map(|subdir| Ask::meta(&format!("root/src/{subdir}/{id}")));
        let mut steps: Vec<Step> = probes.map(|ask| ask.fail(FsError::NotFound)).into();
        steps.extend([
            Ask::dir_read("root/src/new").then(entries(&[])),
            Ask::dir_read("root/src/cur").then(entries(&[(&path[13..], FsKind::File)])),
        ]);
        steps
    }

    /// Copies the entry `abc` of `root/src` to `root/dst`, answered
    /// `steps`.
    fn copy(steps: &[Step]) -> Result<String, MaildirEntryCopyError> {
        let (source, target) = (source(), target());
        let options = MaildirOptions::default();
        let unique = unique();
        let coroutine = maildir_entry_copy(IO, "abc", &source, &target, None, &options, &unique);

        script(coroutine, steps)
    }

    #[test]
    fn cur_copy_stages_in_tmp_mints_fresh_id_and_preserves_flags() {
        let id = "1700000000.abc.host,U=999";
        let path = "root/src/cur/1700000000.abc.host,U=999:2,FS";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let final_path = "root/dst/cur/1.#4M2P3.host:2,FS";
        let mut steps = locate(id, path);
        steps.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).done(),
            Ask::meta(final_path).fail(FsError::NotFound),
            Ask::rename(staged, final_path).done(),
            Ask::dir_sync("root/dst/cur").done(),
        ]);

        let (source, target) = (source(), target());
        let options = MaildirOptions::default();
        let unique = unique();
        let coroutine = maildir_entry_copy(IO, id, &source, &target, None, &options, &unique);

        let id = script(coroutine, &steps).unwrap();
        assert_eq!(id, "1.#4M2P3.host");
    }

    #[test]
    fn a_name_taken_in_the_target_fails_the_copy_and_removes_the_tmp_file() {
        let path = "root/src/cur/abc:2,S";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let final_path = "root/dst/cur/1.#4M2P3.host:2,S";
        let mut steps = locate("abc", path);
        steps.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).done(),
            Ask::meta(final_path).then(Reply::Kind(FsKind::File)),
            Ask::file_remove(staged).done(),
        ]);

        let MaildirEntryCopyError::Fs(err) = copy(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::AlreadyExists), "{err:?}");
        assert_eq!(err.path.as_str(), final_path);
    }

    #[test]
    fn a_failed_copy_removes_its_tmp_file_and_names_the_source() {
        let path = "root/src/cur/abc:2,S";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let mut steps = locate("abc", path);
        steps.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).fail(FsError::NotFound),
            Ask::file_remove(staged).done(),
        ]);

        let MaildirEntryCopyError::Fs(err) = copy(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::NotFound), "{err:?}");
        assert_eq!(err.path.as_str(), path);
    }

    #[test]
    fn a_sync_failing_removes_the_tmp_file() {
        let path = "root/src/cur/abc:2,S";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let mut steps = locate("abc", path);
        steps.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).fail(FsError::PermissionDenied),
            Ask::file_remove(staged).done(),
        ]);

        let MaildirEntryCopyError::Fs(err) = copy(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), staged);
    }

    #[test]
    fn a_rename_failing_removes_the_tmp_file() {
        let path = "root/src/cur/abc:2,S";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let final_path = "root/dst/cur/1.#4M2P3.host:2,S";
        let mut steps = locate("abc", path);
        steps.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).done(),
            Ask::meta(final_path).fail(FsError::NotFound),
            Ask::rename(staged, final_path).fail(FsError::PermissionDenied),
            Ask::file_remove(staged).done(),
        ]);

        let MaildirEntryCopyError::Fs(err) = copy(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), staged);
    }

    #[test]
    fn a_tmp_file_that_cannot_be_removed_keeps_the_error_of_the_copy() {
        let path = "root/src/cur/abc:2,S";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let final_path = "root/dst/cur/1.#4M2P3.host:2,S";
        let mut sync = locate("abc", path);
        sync.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).fail(FsError::PermissionDenied),
            Ask::file_remove(staged).fail(FsError::failed(fmt::Error)),
        ]);
        let mut rename = locate("abc", path);
        rename.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).done(),
            Ask::meta(final_path).fail(FsError::NotFound),
            Ask::rename(staged, final_path).fail(FsError::PermissionDenied),
            Ask::file_remove(staged).fail(FsError::failed(fmt::Error)),
        ]);

        for steps in [sync, rename] {
            let MaildirEntryCopyError::Fs(err) = copy(&steps).unwrap_err() else {
                panic!("expected a filesystem error");
            };
            assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
            assert_eq!(err.path.as_str(), staged);
        }
    }

    #[test]
    fn a_target_tmp_gone_is_created_before_the_copy() {
        let path = "root/src/cur/abc:2,S";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let final_path = "root/dst/cur/1.#4M2P3.host:2,S";
        let mut steps = locate("abc", path);
        steps.extend([
            Ask::file_create(staged).fail(FsError::NotFound),
            Ask::dir_create("root/dst/tmp").done(),
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).done(),
            Ask::meta(final_path).fail(FsError::NotFound),
            Ask::rename(staged, final_path).done(),
            Ask::dir_sync("root/dst/cur").done(),
        ]);

        assert_eq!(copy(&steps).unwrap(), "1.#4M2P3.host");
    }

    #[test]
    fn a_copy_of_a_missing_entry_fails_before_any_change() {
        let (source, target) = (source(), target());
        let options = MaildirOptions::default();
        let unique = unique();
        let coroutine = maildir_entry_copy(IO, "abc", &source, &target, None, &options, &unique);

        let run = tree(coroutine, &[&[]]);
        assert!(matches!(run.output, Err(MaildirEntryCopyError::Locate(_))));
        let change = |ask: &Ask| !matches!(ask, Ask::Meta(_) | Ask::DirRead(_));
        assert!(!run.asks.iter().any(change), "{:?}", run.asks);
    }
}

mod delete {
    use io_free::{
        fs::{Fs, path::FsKind},
        io::Io,
    };
    use io_maildir::{entry::delete::*, maildir::Maildir};

    use crate::scripted::*;

    const IO: Io<Fs> = Io::new();

    #[test]
    fn the_located_file_is_removed() {
        let maildir = Maildir::from_path("root");
        let tree = [("root/cur/abc:2,S", FsKind::File)];
        let run = tree_of(&maildir, &tree);
        run.unwrap();
    }

    fn tree_of(maildir: &Maildir, files: &[(&str, FsKind)]) -> Result<(), MaildirEntryDeleteError> {
        let run = tree(maildir_entry_delete(IO, maildir, "abc"), &[files]);
        assert_eq!(
            run.asks.last(),
            Some(&Ask::FileRemove("root/cur/abc:2,S".into()))
        );
        run.output
    }
}

mod headers {
    use io_maildir::{entry::headers::*, flag::KeywordHeader};

    #[test]
    fn extract_x_keywords_comma_separated() {
        let msg = b"From: a@b\r\nX-Keywords: Work, Personal,Urgent\r\n\r\nbody";
        let kws = extract_keywords_header(msg, KeywordHeader::XKeywords);
        assert_eq!(kws, vec!["Work", "Personal", "Urgent"]);
    }

    #[test]
    fn extract_x_label_space_separated() {
        let msg = b"X-Label: work personal urgent\n\nbody";
        let kws = extract_keywords_header(msg, KeywordHeader::XLabel);
        assert_eq!(kws, vec!["work", "personal", "urgent"]);
    }

    #[test]
    fn extract_handles_line_folding() {
        let msg = b"X-Keywords: Work,\r\n    Personal,\r\n\tUrgent\r\n\r\nbody";
        let kws = extract_keywords_header(msg, KeywordHeader::XKeywords);
        assert_eq!(kws, vec!["Work", "Personal", "Urgent"]);
    }

    #[test]
    fn extract_missing_header() {
        let msg = b"From: a@b\r\n\r\nbody";
        let kws = extract_keywords_header(msg, KeywordHeader::XKeywords);
        assert!(kws.is_empty());
    }

    #[test]
    fn strip_removes_named_headers() {
        let msg = b"From: a@b\r\nX-Mozilla-Status: 0001\r\nDate: now\r\n\r\nbody";
        let out = strip_headers(msg, &["X-Mozilla-Status"]);
        assert_eq!(out, b"From: a@b\r\nDate: now\r\n\r\nbody");
    }

    #[test]
    fn strip_removes_folded_continuations() {
        let msg = b"From: a@b\r\nX-Keywords: Work,\r\n    Personal\r\nDate: now\r\n\r\nbody";
        let out = strip_headers(msg, &["X-Keywords"]);
        assert_eq!(out, b"From: a@b\r\nDate: now\r\n\r\nbody");
    }

    #[test]
    fn strip_case_insensitive() {
        let msg = b"x-keywords: Work\r\n\r\nbody";
        let out = strip_headers(msg, &["X-Keywords"]);
        assert_eq!(out, b"\r\nbody");
    }

    #[test]
    fn inject_after_date_header() {
        let msg = b"From: a@b\r\nDate: now\r\nSubject: hi\r\n\r\nbody";
        let out = inject_header(msg, "X-Keywords", "Work, Personal");
        assert_eq!(
            out,
            b"From: a@b\r\nDate: now\r\nX-Keywords: Work, Personal\r\nSubject: hi\r\n\r\nbody"
        );
    }

    #[test]
    fn inject_without_date_prepends() {
        let msg = b"From: a@b\r\nSubject: hi\r\n\r\nbody";
        let out = inject_header(msg, "X-Keywords", "Work");
        assert_eq!(
            out,
            b"X-Keywords: Work\r\nFrom: a@b\r\nSubject: hi\r\n\r\nbody"
        );
    }

    #[test]
    fn inject_lf_message_keeps_lf() {
        let msg = b"Date: now\n\nbody";
        let out = inject_header(msg, "X-Keywords", "Work");
        assert_eq!(out, b"Date: now\nX-Keywords: Work\n\nbody");
    }
}

mod list {
    use alloc::{
        collections::BTreeSet,
        string::{String, ToString},
        vec::Vec,
    };

    use io_free::{
        fs::{Fs, dir::FsDirEntry, path::FsKind},
        io::Io,
    };
    use io_maildir::{
        entry::{MaildirEntry, list::*},
        maildir::Maildir,
    };

    use crate::scripted::*;

    const IO: Io<Fs> = Io::new();
    const FILE: FsKind = FsKind::File;
    const MISSING: FsKind = FsKind::Missing;

    fn maildir() -> Maildir {
        Maildir::from_path("root")
    }

    /// Lists a Maildir holding the next of `reads` each time its
    /// subdirectories are read again, returning the paths listed and the
    /// requests it took.
    fn list(reads: &[&[(&str, FsKind)]]) -> (Result<Vec<String>, MaildirEntryListError>, usize) {
        let maildir = maildir();
        let run = tree(maildir_entry_list(IO, &maildir), reads);
        let paths = |entries: BTreeSet<MaildirEntry>| {
            let entries = entries.iter();
            entries.map(|entry| entry.path().to_string()).collect()
        };
        (run.output.map(paths), run.asks.len())
    }

    #[test]
    fn empty_maildir_returns_empty() {
        let (out, requests) = list(&[&[]]);
        assert!(out.unwrap().is_empty());
        assert_eq!(requests, 2);
    }

    #[test]
    fn a_listing_keeps_the_files_and_costs_one_read_of_each_subdirectory() {
        let tree = [
            ("root/new/a", FILE),
            ("root/cur/b:2,S", FILE),
            ("root/cur/.hidden", FILE),
            ("root/cur/folder", FsKind::Dir),
            ("root/cur/socket", FsKind::Other),
            ("root/tmp/c", FILE),
        ];

        let (out, requests) = list(&[&tree]);
        assert_eq!(out.unwrap(), ["root/cur/b:2,S", "root/new/a"]);
        assert_eq!(requests, 2);
    }

    #[test]
    fn an_entry_gone_while_read_is_listed_under_the_name_it_took() {
        let first = [("root/cur/a:2,", MISSING), ("root/cur/b:2,S", FILE)];
        let second = [("root/cur/a:2,S", FILE), ("root/cur/b:2,S", FILE)];

        let (out, requests) = list(&[&first, &second]);
        assert_eq!(out.unwrap(), ["root/cur/a:2,S", "root/cur/b:2,S"]);
        assert_eq!(requests, 2 * 2);
    }

    #[test]
    fn a_maildir_that_keeps_changing_is_an_error_not_a_short_listing() {
        let tree = [("root/cur/a:2,", MISSING), ("root/cur/b:2,S", FILE)];

        let (out, requests) = list(&[&tree]);
        out.unwrap_err();
        assert_eq!(requests, 3 * 2);
    }

    #[test]
    fn a_dangling_link_is_skipped_without_reading_again() {
        let maildir = maildir();
        let link = FsDirEntry {
            name: "a:2,S".into(),
            kind: MISSING,
            link: true,
        };
        let steps = [
            Ask::dir_read("root/new").then(entries(&[])),
            Ask::dir_read("root/cur").then(Reply::Entries(vec![link])),
        ];

        let found = script(maildir_entry_list(IO, &maildir), &steps).unwrap();
        assert!(found.is_empty());
    }
}

mod locate {
    use alloc::vec::Vec;

    use io_free::{
        fs::{Fs, dir::FsDirEntry, path::FsKind},
        io::Io,
    };
    use io_maildir::{
        entry::locate::*,
        flag::MaildirFlag,
        maildir::{Maildir, MaildirSubdir},
        path::MaildirFsPath,
    };

    use crate::scripted::*;

    const IO: Io<Fs> = Io::new();
    const FILE: FsKind = FsKind::File;
    const MISSING: FsKind = FsKind::Missing;

    fn maildir() -> Maildir {
        Maildir::from_path("root")
    }

    /// Locates `id` in a Maildir holding the next of `reads` each time
    /// its subdirectories are read again, returning the outcome and the
    /// requests it took.
    fn locate(
        id: &str,
        reads: &[&[(&str, FsKind)]],
    ) -> (
        Result<MaildirEntryLocateOutput, MaildirEntryLocateError>,
        Vec<Ask>,
    ) {
        let maildir = maildir();
        let run = tree(maildir_entry_locate(IO, &maildir, id), reads);
        (run.output, run.asks)
    }

    fn locate_error(id: &str, new: &[&str], cur: &[&str]) -> MaildirEntryLocateError {
        match locate_scanned_result(id, new, cur) {
            Err(err) => err,
            Ok(out) => panic!("expected NotFound, got {}", out.path),
        }
    }

    fn locate_scanned(id: &str, new: &[&str], cur: &[&str]) -> MaildirEntryLocateOutput {
        locate_scanned_result(id, new, cur)
            .unwrap_or_else(|err| panic!("expected entry, got {err:?}"))
    }

    fn locate_scanned_result(
        id: &str,
        new: &[&str],
        cur: &[&str],
    ) -> Result<MaildirEntryLocateOutput, MaildirEntryLocateError> {
        let paths = new.iter().chain(cur);
        let tree: Vec<(&str, FsKind)> = paths.map(|path| (*path, FILE)).collect();
        locate(id, &[&tree]).0
    }

    /// The requests probing `id` in new, tmp then cur.
    fn probes(id: &str) -> [Ask; 3] {
        ["new", "tmp", "cur"].map(|subdir| Ask::meta(&format!("root/{subdir}/{id}")))
    }

    #[test]
    fn found_in_new_returns_ok() {
        let (out, asks) = locate("abc", &[&[("root/new/abc", FILE)]]);
        let out = out.unwrap();
        assert_eq!(out.path, MaildirFsPath::from("root/new/abc"));
        assert_eq!(out.subdir, MaildirSubdir::New);
        assert_eq!(asks, [Ask::meta("root/new/abc")]);
    }

    #[test]
    fn not_found_returns_error() {
        let (out, asks) = locate("abc", &[&[]]);
        assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
        assert!(asks.contains(&Ask::dir_read("root/new")));
        assert!(asks.contains(&Ask::dir_read("root/cur")));
    }

    #[test]
    fn suffixed_new_is_found_by_logical_id_with_flags() {
        let out = locate_scanned("abc,U=5", &["root/new/abc,U=5:2,F"], &[]);
        assert_eq!(out.path, MaildirFsPath::from("root/new/abc,U=5:2,F"));
        assert_eq!(out.subdir, MaildirSubdir::New);
        assert!(out.flags.contains(&MaildirFlag::Flagged));
    }

    #[test]
    fn prefix_cur_candidate_is_not_a_match() {
        assert!(matches!(
            locate_error("abc", &[], &["root/cur/abc123:2,S"]),
            MaildirEntryLocateError::NotFound(_)
        ));
        assert!(matches!(
            locate_error("1", &[], &["root/cur/123:2,S"]),
            MaildirEntryLocateError::NotFound(_)
        ));
    }

    #[test]
    fn exact_complete_basename_and_stale_suffix_are_handled_exactly() {
        let out = locate_scanned("abc:2,S", &[], &["root/cur/abc:2,S"]);
        assert_eq!(out.path, MaildirFsPath::from("root/cur/abc:2,S"));
        assert_eq!(out.subdir, MaildirSubdir::Cur);
        assert!(out.flags.contains(&MaildirFlag::Seen));
        assert!(matches!(
            locate_error("abc:2,F", &[], &["root/cur/abc:2,S"]),
            MaildirEntryLocateError::NotFound(_)
        ));
    }

    #[test]
    fn scan_priority_is_new_then_cur_then_lexicographic() {
        let out = locate_scanned(
            "abc",
            &["root/new/abc:2,F", "root/new/abc:2,S"],
            &["root/cur/abc:2,S"],
        );
        assert_eq!(out.path, MaildirFsPath::from("root/new/abc:2,F"));
        assert_eq!(out.subdir, MaildirSubdir::New);
    }

    #[test]
    fn exact_tmp_flags_are_parsed_and_suffixed_tmp_is_not_scanned() {
        let (out, asks) = locate("abc:2,F", &[&[("root/tmp/abc:2,F", FILE)]]);
        let out = out.unwrap();
        assert_eq!(asks, probes("abc:2,F")[..2]);
        assert_eq!(out.subdir, MaildirSubdir::Tmp);
        assert!(out.flags.contains(&MaildirFlag::Flagged));

        let (out, _) = locate("abc", &[&[("root/tmp/abc:2,F", FILE)]]);
        assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
    }

    #[test]
    fn invalid_inputs_fail_before_yielding() {
        for id in ["", ".hidden", "a/b", "a\0b"] {
            let maildir = maildir();
            let out = script(maildir_entry_locate(IO, &maildir, id), &[]);
            assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
        }

        let mut maildir = maildir();
        maildir.separator = ';';

        for id in ["a\\b", "a:b"] {
            let out = script(maildir_entry_locate(IO, &maildir, id), &[]);
            assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
        }
    }

    #[test]
    fn a_backslash_is_a_valid_basename_on_the_colon() {
        let (out, _) = locate("a\\b", &[&[("root/new/a\\b", FILE)]]);
        let out = out.unwrap();
        assert_eq!(out.path, MaildirFsPath::from("root/new/a\\b"));
        assert_eq!(out.subdir, MaildirSubdir::New);
    }

    #[test]
    fn candidates_that_are_no_files_are_skipped() {
        let tree = [
            ("root/cur/abc:2,F", FsKind::Dir),
            ("root/cur/abc:2,R", FsKind::Other),
            ("root/cur/abc:2,S", FILE),
        ];
        let (out, _) = locate("abc", &[&tree]);
        assert_eq!(out.unwrap().path, MaildirFsPath::from("root/cur/abc:2,S"));

        let (out, _) = locate("abc", &[&tree[..2]]);
        assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
    }

    #[test]
    fn a_candidate_gone_while_read_is_located_under_the_name_it_took() {
        let first = [("root/cur/abc:2,", MISSING)];
        let second = [("root/cur/abc:2,S", FILE)];

        let (out, asks) = locate("abc", &[&first, &second]);
        assert_eq!(out.unwrap().path, MaildirFsPath::from("root/cur/abc:2,S"));

        let reads = [Ask::dir_read("root/new"), Ask::dir_read("root/cur")];
        let expected = [&probes("abc")[..], &reads, &reads].concat();
        assert_eq!(asks, expected);
    }

    #[test]
    fn a_candidate_that_stays_gone_is_not_found() {
        let (out, asks) = locate("abc", &[&[("root/cur/abc:2,", MISSING)]]);
        assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
        assert_eq!(asks.len(), 3 + 3 * 2);
    }

    #[test]
    fn a_complete_basename_costs_no_directory_read() {
        let tree = [("root/cur/abc:2,S", FILE), ("root/cur/abd:2,S", FILE)];

        let (out, asks) = locate("abc:2,S", &[&tree]);
        assert_eq!(out.unwrap().subdir, MaildirSubdir::Cur);
        assert_eq!(asks, probes("abc:2,S"));

        let (out, asks) = locate("abc", &[&tree]);
        assert_eq!(out.unwrap().path, MaildirFsPath::from("root/cur/abc:2,S"));
        let reads = [Ask::dir_read("root/new"), Ask::dir_read("root/cur")];
        assert_eq!(asks, [&probes("abc")[..], &reads].concat());
    }

    #[test]
    fn an_exact_name_wins_over_a_scanned_one() {
        let tree = [
            ("root/cur/abc", FILE),
            ("root/new/abc:2,F", FILE),
            ("root/tmp/abd", FILE),
            ("root/cur/abd", FILE),
        ];

        let (out, _) = locate("abc", &[&tree]);
        assert_eq!(out.unwrap().path, MaildirFsPath::from("root/cur/abc"));
        let (out, _) = locate("abd", &[&tree]);
        assert_eq!(out.unwrap().subdir, MaildirSubdir::Tmp);
    }

    #[test]
    fn a_dangling_link_is_no_entry_gone() {
        let maildir = maildir();
        let link = FsDirEntry {
            name: "abc:2,S".into(),
            kind: MISSING,
            link: true,
        };
        let mut steps: Vec<Step> = probes("abc")
            .map(|ask| ask.fail(io_free::fs::FsError::NotFound))
            .into();
        steps.push(Ask::dir_read("root/new").then(entries(&[])));
        steps.push(Ask::dir_read("root/cur").then(Reply::Entries(vec![link])));

        let out = script(maildir_entry_locate(IO, &maildir, "abc"), &steps);
        assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
    }
}

mod locate_many {
    use alloc::{collections::BTreeMap, string::ToString, vec::Vec};

    use io_free::{
        fs::{Fs, path::FsKind},
        io::Io,
    };
    use io_maildir::{
        entry::{
            locate::{MaildirEntryLocateError, MaildirEntryLocateOutput, maildir_entry_locate},
            locate_many::*,
        },
        maildir::{Maildir, MaildirSubdir},
        path::MaildirFsPath,
    };

    use crate::scripted::*;

    const IO: Io<Fs> = Io::new();
    const FILE: FsKind = FsKind::File;
    const MISSING: FsKind = FsKind::Missing;

    fn maildir() -> Maildir {
        Maildir::from_path("root")
    }

    /// Locates `ids` in a Maildir holding the next of `reads` each time
    /// its subdirectories are read again, returning what was found and
    /// the requests it took.
    fn locate(
        ids: &[&str],
        reads: &[&[(&str, FsKind)]],
    ) -> (BTreeMap<String, MaildirEntryLocateOutput>, usize) {
        let maildir = maildir();
        let run = tree(maildir_entry_locate_many(IO, &maildir, ids), reads);
        (run.output.unwrap(), run.asks.len())
    }

    /// Locates `id` alone with [`maildir_entry_locate`] in a Maildir
    /// holding `tree`.
    fn locate_one(id: &str, files: &[(&str, FsKind)]) -> Option<MaildirFsPath> {
        let maildir = maildir();
        match tree(maildir_entry_locate(IO, &maildir, id), &[files]).output {
            Ok(out) => Some(out.path),
            Err(MaildirEntryLocateError::NotFound(_)) => None,
            Err(err) => panic!("unexpected {err:?}"),
        }
    }

    #[test]
    fn any_number_of_ids_costs_one_read_of_each_subdirectory() {
        let tree = [
            ("root/new/a", FILE),
            ("root/cur/b:2,S", FILE),
            ("root/cur/c:2,FS", FILE),
            ("root/cur/d:2,", FILE),
        ];

        let (found, requests) = locate(&["a", "b", "c:2,FS", "missing"], &[&tree]);
        let paths: Vec<&str> = found.values().map(|out| out.path.as_str()).collect();

        assert_eq!(paths, ["root/new/a", "root/cur/b:2,S", "root/cur/c:2,FS"]);
        assert_eq!(found["b"].subdir, MaildirSubdir::Cur);
        assert_eq!(found["c:2,FS"].flags.to_string(), "FS");
        assert_eq!(requests, 3);
    }

    #[test]
    fn each_id_resolves_as_it_does_alone() {
        let tree = [
            ("root/new/a:2,F", FILE),
            ("root/cur/a", FILE),
            ("root/tmp/b", FILE),
            ("root/cur/b", FILE),
            ("root/tmp/c:2,S", FILE),
            ("root/new/d:2,S", FILE),
            ("root/new/d:2,F", FILE),
            ("root/cur/d:2,", FILE),
            ("root/cur/e:2,S", FsKind::Dir),
            ("root/cur/.f", FILE),
            ("root/cur/g1:2,S", FILE),
        ];
        let ids = ["a", "b", "c", "c:2,S", "d", "e", ".f", "g", "", "a/b"];

        let (found, _) = locate(&ids, &[&tree]);

        for id in ids {
            let alone = locate_one(id, &tree);
            let batched = found.get(id).map(|out| out.path.clone());
            assert_eq!(batched, alone, "{id:?}");
        }
    }

    #[test]
    fn a_match_gone_while_read_is_looked_for_again() {
        let first = [("root/cur/a:2,", MISSING), ("root/cur/b:2,S", FILE)];
        let second = [("root/cur/a:2,S", FILE), ("root/cur/b:2,S", FILE)];

        let (found, requests) = locate(&["a", "b"], &[&first, &second]);
        assert_eq!(found["a"].path, MaildirFsPath::from("root/cur/a:2,S"));
        assert_eq!(requests, 2 * 3);

        let (found, requests) = locate(&["a", "b"], &[&first]);
        assert!(!found.contains_key("a") && found.contains_key("b"));
        assert_eq!(requests, 3 * 3);
    }
}

mod r#move {
    use alloc::vec::Vec;

    use io_free::{
        fs::{Fs, FsError, path::FsKind},
        io::Io,
    };
    use io_maildir::{entry::r#move::*, maildir::Maildir, options::MaildirOptions};

    use crate::scripted::*;

    const IO: Io<Fs> = Io::new();

    fn source() -> Maildir {
        Maildir::from_path("root/src")
    }

    fn target() -> Maildir {
        Maildir::from_path("root/dst")
    }

    #[test]
    fn cur_move_mints_fresh_id_and_preserves_flags() {
        let id = "1700000000.abc.host,U=999";
        let path = "root/src/cur/1700000000.abc.host,U=999:2,FS";
        let final_path = "root/dst/cur/1.#4M2P3.host:2,FS";
        let probes =
            ["new", "tmp", "cur"].map(|subdir| Ask::meta(&format!("root/src/{subdir}/{id}")));
        let mut steps: Vec<Step> = probes.map(|ask| ask.fail(FsError::NotFound)).into();
        steps.extend([
            Ask::dir_read("root/src/new").then(entries(&[])),
            Ask::dir_read("root/src/cur").then(entries(&[(&path[13..], FsKind::File)])),
            Ask::meta(final_path).fail(FsError::NotFound),
            Ask::rename(path, final_path).done(),
            Ask::dir_sync("root/dst/cur").done(),
            Ask::dir_sync("root/src/cur").done(),
        ]);

        let (source, target) = (source(), target());
        let options = MaildirOptions::default();
        let unique = unique();
        let coroutine = maildir_entry_move(IO, id, &source, &target, None, &options, &unique);

        let id = script(coroutine, &steps).unwrap();
        assert_eq!(id, "1.#4M2P3.host");
    }

    #[test]
    fn a_name_taken_in_the_target_fails_the_move_before_the_rename() {
        let path = "root/src/cur/abc:2,S";
        let final_path = "root/dst/cur/1.#4M2P3.host:2,S";
        let probes =
            ["new", "tmp", "cur"].map(|subdir| Ask::meta(&format!("root/src/{subdir}/abc")));
        let mut steps: Vec<Step> = probes.map(|ask| ask.fail(FsError::NotFound)).into();
        steps.extend([
            Ask::dir_read("root/src/new").then(entries(&[])),
            Ask::dir_read("root/src/cur").then(entries(&[(&path[13..], FsKind::File)])),
            Ask::meta(final_path).then(Reply::Kind(FsKind::File)),
        ]);

        let (source, target) = (source(), target());
        let options = MaildirOptions::default();
        let unique = unique();
        let coroutine = maildir_entry_move(IO, "abc", &source, &target, None, &options, &unique);

        let MaildirEntryMoveError::Fs(err) = script(coroutine, &steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::AlreadyExists), "{err:?}");
        assert_eq!(err.path.as_str(), final_path);
    }
}

mod read {
    use io_free::{
        fs::{Fs, FsError},
        io::Io,
    };
    use io_maildir::{
        entry::{MaildirEntry, read::*},
        maildir::Maildir,
        options::MaildirOptions,
    };

    use crate::scripted::*;

    const IO: Io<Fs> = Io::new();

    fn entries() -> Vec<MaildirEntry> {
        ["root/cur/1:2,S", "root/cur/2:2,S", "root/cur/3:2,S"]
            .map(MaildirEntry::from_path)
            .into()
    }

    #[test]
    fn an_unreadable_entry_is_returned_and_the_rest_read() {
        let maildir = Maildir::from_path("root");
        let entries = entries();
        let options = MaildirOptions::default();
        let steps = [
            Ask::file_read("root/cur/1:2,S").then(Reply::Bytes(b"a".into())),
            Ask::file_read("root/cur/2:2,S").fail(FsError::PermissionDenied),
            Ask::file_read("root/cur/3:2,S").then(Reply::Bytes(b"c".into())),
        ];

        let coroutine = maildir_entry_read_readable(IO, &maildir, &entries, &options);
        let read = script(coroutine, &steps).unwrap();
        assert_eq!(read.entries.len(), 2);
        assert_eq!(read.unreadable.len(), 1);
        assert_eq!(read.unreadable[0].error.path.as_str(), "root/cur/2:2,S");
    }

    #[test]
    fn an_interruption_ends_the_reads() {
        let maildir = Maildir::from_path("root");
        let entries = entries();
        let options = MaildirOptions::default();
        let steps = [Ask::file_read("root/cur/1:2,S").fail(FsError::Interrupted)];

        let coroutine = maildir_entry_read_readable(IO, &maildir, &entries, &options);
        let err = script(coroutine, &steps).unwrap_err();
        let MaildirEntryReadError::Fs(err) = err;
        assert!(err.is_interrupted());
    }
}

mod store {
    use core::fmt;

    use alloc::string::ToString;

    use io_free::{
        fs::{Fs, FsError, path::FsKind},
        io::Io,
    };
    use io_maildir::{
        entry::store::*,
        flag::{MaildirFlag, MaildirFlags},
        maildir::{Maildir, MaildirSubdir},
        options::MaildirOptions,
    };

    use crate::scripted::*;

    const IO: Io<Fs> = Io::new();

    fn maildir() -> Maildir {
        Maildir::from_path("root")
    }

    #[test]
    fn full_flow_returns_ok() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta("root/new/1.#4M2P3.host").fail(FsError::NotFound),
            Ask::rename(tmp, "root/new/1.#4M2P3.host").done(),
            Ask::dir_sync("root/new").done(),
        ];

        let maildir = maildir();
        let flags = MaildirFlags::default();
        let options = MaildirOptions::default();
        let unique = unique();
        let subdir = MaildirSubdir::New;
        let contents = b"hello".to_vec();
        let coroutine =
            maildir_entry_store(IO, &maildir, subdir, &flags, contents, &options, &unique);

        let out = script(coroutine, &steps).unwrap();
        assert!(out.id.starts_with("1."));
        assert!(out.path.as_str().contains("/new/"));
    }

    /// Stores `hello` into `new/` of the root Maildir, answered `steps`.
    fn store_new(steps: &[Step]) -> Result<MaildirEntryStoreOutput, MaildirEntryStoreError> {
        let maildir = maildir();
        let flags = MaildirFlags::default();
        let options = MaildirOptions::default();
        let unique = unique();
        let subdir = MaildirSubdir::New;
        let contents = b"hello".to_vec();
        let coroutine =
            maildir_entry_store(IO, &maildir, subdir, &flags, contents, &options, &unique);

        script(coroutine, steps)
    }

    #[test]
    fn a_name_taken_fails_the_delivery_and_removes_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let path = "root/new/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta(path).then(Reply::Kind(FsKind::File)),
            Ask::file_remove(tmp).done(),
        ];

        let MaildirEntryStoreError::Fs(err) = store_new(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::AlreadyExists), "{err:?}");
        assert_eq!(err.path.as_str(), path);
    }

    #[test]
    fn a_tmp_file_already_there_fails_the_delivery_naming_it() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [Ask::file_create(tmp).fail(FsError::AlreadyExists)];

        let MaildirEntryStoreError::Fs(err) = store_new(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::AlreadyExists), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_tmp_gone_is_created_and_the_write_asked_again() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let path = "root/new/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).fail(FsError::NotFound),
            Ask::dir_create("root/tmp").done(),
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta(path).fail(FsError::NotFound),
            Ask::rename(tmp, path).done(),
            Ask::dir_sync("root/new").done(),
        ];

        assert_eq!(store_new(&steps).unwrap().path.as_str(), path);
    }

    #[test]
    fn the_message_reaches_the_host_without_a_copy() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let path = "root/new/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).fail(FsError::NotFound),
            Ask::dir_create("root/tmp").done(),
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, &[b'x'; 4096]).done(),
            Ask::file_sync(tmp).done(),
            Ask::meta(path).fail(FsError::NotFound),
            Ask::rename(tmp, path).done(),
            Ask::dir_sync("root/new").done(),
        ];

        let maildir = maildir();
        let flags = MaildirFlags::default();
        let options = MaildirOptions::default();
        let unique = unique();
        let subdir = MaildirSubdir::New;
        let contents = alloc::vec![b'x'; 4096];
        let given = contents.as_ptr();
        let coroutine =
            maildir_entry_store(IO, &maildir, subdir, &flags, contents, &options, &unique);

        let out = run(coroutine, &steps);
        out.output.unwrap();
        let handed = out.asks.iter().find_map(|ask| match ask {
            Ask::FileWrite(_, bytes) => Some(bytes.as_ptr()),
            _ => None,
        });
        assert_eq!(handed, Some(given), "the bytes were copied");
    }

    #[test]
    fn a_write_failing_removes_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).done(),
        ];

        let MaildirEntryStoreError::Fs(err) = store_new(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_sync_failing_removes_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).done(),
        ];

        let MaildirEntryStoreError::Fs(err) = store_new(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_rename_failing_removes_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let path = "root/new/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta(path).fail(FsError::NotFound),
            Ask::rename(tmp, path).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).done(),
        ];

        let MaildirEntryStoreError::Fs(err) = store_new(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_tmp_file_that_cannot_be_removed_keeps_the_error_of_the_delivery() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let path = "root/new/1.#4M2P3.host";
        let sync = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).fail(FsError::failed(fmt::Error)),
        ];
        let rename = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta(path).fail(FsError::NotFound),
            Ask::rename(tmp, path).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).fail(FsError::failed(fmt::Error)),
        ];

        for steps in [&sync[..], &rename[..]] {
            let MaildirEntryStoreError::Fs(err) = store_new(steps).unwrap_err() else {
                panic!("expected a filesystem error");
            };
            assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
            assert_eq!(err.path.as_str(), tmp);
        }
    }

    #[test]
    fn an_interrupted_sync_or_rename_leaves_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let path = "root/new/1.#4M2P3.host";
        let sync = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).fail(FsError::Interrupted),
        ];
        let rename = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta(path).fail(FsError::NotFound),
            Ask::rename(tmp, path).fail(FsError::Interrupted),
        ];

        for steps in [&sync[..], &rename[..]] {
            let MaildirEntryStoreError::Fs(err) = store_new(steps).unwrap_err() else {
                panic!("expected a filesystem error");
            };
            assert!(err.is_interrupted(), "{err:?}");
        }
    }

    #[test]
    fn an_interrupted_removal_of_the_tmp_file_interrupts_the_delivery() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).fail(FsError::Interrupted),
        ];

        let MaildirEntryStoreError::Fs(err) = store_new(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(err.is_interrupted(), "{err:?}");
    }

    #[test]
    fn a_delivery_into_tmp_renames_its_file_onto_itself() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::rename(tmp, tmp).done(),
            Ask::dir_sync("root/tmp").done(),
        ];

        let maildir = maildir();
        let flags = MaildirFlags::default();
        let options = MaildirOptions::default();
        let unique = unique();
        let subdir = MaildirSubdir::Tmp;
        let contents = b"hello".to_vec();
        let coroutine =
            maildir_entry_store(IO, &maildir, subdir, &flags, contents, &options, &unique);

        assert_eq!(script(coroutine, &steps).unwrap().path.as_str(), tmp);
    }

    /// Stores a seen entry in `maildir` from the host `hostname`, every
    /// other input fixed, returning the name it was given.
    fn store(maildir: Maildir, hostname: &str) -> String {
        let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
        let options = MaildirOptions::default();
        let mut unique = unique();
        unique.hostname = hostname.into();
        let subdir = MaildirSubdir::Cur;
        let coroutine =
            maildir_entry_store(IO, &maildir, subdir, &seen, Vec::new(), &options, &unique);

        let run = tree(coroutine, &[&[]]);
        let out = run.output.unwrap();
        out.path.file_name().unwrap().to_string()
    }

    #[test]
    fn the_name_is_made_of_the_answers_alone() {
        assert_eq!(store(maildir(), "host"), "1.#4M2P3.host:2,S");
        assert_eq!(store(maildir(), "host"), "1.#4M2P3.host:2,S");
    }

    #[test]
    fn the_name_takes_the_separator_of_its_maildir() {
        let mut maildir = maildir();
        maildir.separator = ';';

        assert_eq!(store(maildir, "host"), "1.#4M2P3.host;2,S");
    }

    #[test]
    fn a_hostname_adds_no_path_segment_nor_info_section_to_the_name() {
        let name = store(maildir(), "mail/host:25\0x");
        assert_eq!(name, "1.#4M2P3.mail\\057host\\07225\\000x:2,S");

        let mut maildir = maildir();
        maildir.separator = ';';

        let name = store(maildir, "mail/host:25\0x;y\\z");
        assert_eq!(name, "1.#4M2P3.mail_host_25_x_y_z;2,S");
    }

    #[test]
    fn a_keyword_file_and_its_entry_share_a_name_in_turn() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let keywords = "root/dovecot-keywords";
        let steps = [
            Ask::meta(keywords).fail(FsError::NotFound),
            Ask::meta(keywords).fail(FsError::NotFound),
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"0 Work\n").done(),
            Ask::file_sync(tmp).done(),
            Ask::rename(tmp, keywords).done(),
            Ask::dir_sync("root").done(),
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta("root/cur/1.#4M2P3.host:2,Sa").fail(FsError::NotFound),
            Ask::rename(tmp, "root/cur/1.#4M2P3.host:2,Sa").done(),
            Ask::dir_sync("root/cur").done(),
        ];

        let maildir = maildir();
        let mut flags = MaildirFlags::from_iter([MaildirFlag::Seen]);
        flags.extend_keywords(["Work"]);
        let options = MaildirOptions {
            dovecot_keywords: true,
            ..Default::default()
        };
        let unique = unique();
        let subdir = MaildirSubdir::Cur;
        let contents = b"hello".to_vec();
        let coroutine =
            maildir_entry_store(IO, &maildir, subdir, &flags, contents, &options, &unique);

        script(coroutine, &steps).unwrap();
    }

    #[test]
    fn a_maildir_without_tmp_fails_the_delivery_naming_the_path() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).fail(FsError::NotFound),
            Ask::dir_create("root/tmp").done(),
            Ask::file_create(tmp).fail(FsError::NotFound),
        ];

        let err = store_new(&steps).unwrap_err();
        let MaildirEntryStoreError::Fs(err) = err else {
            panic!("expected a filesystem error, got {err:?}");
        };
        assert!(matches!(err.err, FsError::NotFound), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_tmp_that_cannot_be_made_fails_the_delivery_naming_it() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).fail(FsError::NotFound),
            Ask::dir_create("root/tmp").fail(FsError::PermissionDenied),
        ];

        let err = store_new(&steps).unwrap_err();
        let MaildirEntryStoreError::Fs(err) = err else {
            panic!("expected a filesystem error, got {err:?}");
        };
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), "root/tmp");
    }
}
