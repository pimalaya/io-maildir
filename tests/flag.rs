//! # Flags
//!
//! The flags an entry name carries, and the flag coroutines run on the
//! scripted host.

extern crate alloc;

mod scripted;

mod flags {
    use alloc::{collections::BTreeMap, string::ToString, vec::Vec};

    use io_maildir::{entry::MaildirEntry, flag::*};

    fn path(name: &str) -> MaildirEntry {
        MaildirEntry::from_path(name)
    }

    fn keywords(flags: &MaildirFlags) -> Vec<&str> {
        flags.iter().filter_map(MaildirFlag::as_keyword).collect()
    }

    #[test]
    fn an_experimental_info_section_carries_no_flag() {
        let table = BTreeMap::from_iter([('a', "$Important".to_string())]);
        let path = path("/m/cur/1700000008.M8P8.host:1,experimental");

        assert!(MaildirFlags::from(&path).is_empty());
        assert!(MaildirFlags::with_dovecot(&path, &table).is_empty());
    }

    #[test]
    fn the_info_section_starts_at_the_separator_of_the_entry() {
        let mut entry = path("/m/cur/1700000008.M8P8.host;2,FS");
        assert!(MaildirFlags::from(&entry).is_empty());
        assert_eq!(entry.id(), Some("1700000008.M8P8.host;2,FS"));

        entry.separator = ';';
        assert_eq!(MaildirFlags::from(&entry).to_string(), "FS");
        assert_eq!(entry.id(), Some("1700000008.M8P8.host"));
    }

    #[test]
    fn standard_letters_alone_without_a_table_or_a_header() {
        let flags = MaildirFlags::with_keywords(
            &path("/m/cur/1614632942.M1P2.host:2,FRS"),
            b"X-Keywords: NonJunk\r\n\r\nbody",
            &BTreeMap::new(),
            None,
        );

        assert_eq!(flags.to_string(), "FRS");
        assert!(keywords(&flags).is_empty());
    }

    #[test]
    fn unknown_letters_are_dropped_without_a_table() {
        let flags = MaildirFlags::with_keywords(
            &path("/m/cur/1614632942.M1P2.host:2,Sab"),
            b"",
            &BTreeMap::new(),
            None,
        );

        assert_eq!(flags.to_string(), "S");
    }

    #[test]
    fn slot_letters_resolve_through_the_table() {
        let table = BTreeMap::from([('a', "NonJunk".to_string()), ('b', "Later".to_string())]);
        let flags = MaildirFlags::with_keywords(
            &path("/m/cur/1614632942.M1P2.host:2,Sab"),
            b"",
            &table,
            None,
        );

        assert_eq!(keywords(&flags), ["Later", "NonJunk"]);
    }

    #[test]
    fn header_keywords_join_the_letters() {
        let flags = MaildirFlags::with_keywords(
            &path("/m/cur/1614632942.M1P2.host:2,S"),
            b"X-Keywords: NonJunk, Work\r\n\r\nbody",
            &BTreeMap::new(),
            Some(KeywordHeader::XKeywords),
        );

        assert!(flags.iter().any(|flag| *flag == MaildirFlag::Seen));
        assert_eq!(keywords(&flags), ["NonJunk", "Work"]);
    }

    #[test]
    fn both_conventions_compose() {
        let table = BTreeMap::from([('a', "NonJunk".to_string())]);
        let flags = MaildirFlags::with_keywords(
            &path("/m/cur/1614632942.M1P2.host:2,a"),
            b"X-Label: work personal\r\n\r\nbody",
            &table,
            Some(KeywordHeader::XLabel),
        );

        assert_eq!(keywords(&flags), ["NonJunk", "personal", "work"]);
    }

    #[test]
    fn a_size_extension_is_neither_a_letter_nor_a_slot() {
        let table = BTreeMap::from([('a', "NonJunk".to_string())]);
        let flags = MaildirFlags::with_keywords(
            &path("/m/new/1614632942.M1P2.host,S=1234,W=1300"),
            b"",
            &table,
            None,
        );

        assert!(flags.is_empty());
    }
}

mod add {
    use alloc::vec::Vec;

    use io_free::{
        fs::{Fs, path::FsKind},
        io::Io,
    };
    use io_maildir::{
        flag::{MaildirFlag, MaildirFlags, add::*},
        maildir::Maildir,
        options::MaildirOptions,
    };

    use crate::scripted::*;

    pub const IO: Io<Fs> = Io::new();
    pub const FILE: FsKind = FsKind::File;

    pub fn maildir() -> Maildir {
        Maildir::from_path("root")
    }

    fn seen() -> MaildirFlags {
        MaildirFlags::from_iter([MaildirFlag::Seen])
    }

    /// The renames among `asks`.
    pub fn renames(asks: &[Ask]) -> Vec<(&str, &str)> {
        let renames = asks.iter().filter_map(|ask| match ask {
            Ask::Rename(from, to) => Some((from.as_str(), to.as_str())),
            _ => None,
        });
        renames.collect()
    }

    /// Adds `flags` to `id` in a Maildir holding `files`, telling the
    /// outcome and the requests asked.
    fn add(
        id: &str,
        flags: MaildirFlags,
        files: &[(&str, FsKind)],
    ) -> (Result<(), MaildirFlagsAddError>, Vec<Ask>) {
        let maildir = maildir();
        let options = MaildirOptions::default();
        let unique = unique();
        let coroutine = maildir_flags_add(IO, &maildir, id, &flags, &options, &unique);
        let run = tree(coroutine, &[files]);
        (run.output, run.asks)
    }

    #[test]
    fn cur_subdir_renames_with_merged_flags() {
        let (out, asks) = add("abc", seen(), &[("root/cur/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/cur/abc:2,F", "root/cur/abc:2,FS")]);
    }

    #[test]
    fn new_subdir_renames_into_cur() {
        let (out, asks) = add("abc", seen(), &[("root/new/abc", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/new/abc", "root/cur/abc:2,S")]);
    }

    #[test]
    fn new_subdir_without_flags_returns_noop_ok() {
        let (out, asks) = add("abc", MaildirFlags::default(), &[("root/new/abc", FILE)]);
        out.unwrap();
        assert!(renames(&asks).is_empty());
    }

    #[test]
    fn flagged_new_entry_adds_flags_and_moves_to_cur() {
        let (out, asks) = add("abc", seen(), &[("root/new/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/new/abc:2,F", "root/cur/abc:2,FS")]);
    }

    #[test]
    fn adding_an_existing_new_flag_leaves_the_entry_untouched() {
        let flagged = MaildirFlags::from_iter([MaildirFlag::Flagged]);
        let (out, asks) = add("abc", flagged, &[("root/new/abc:2,F", FILE)]);
        out.unwrap();
        assert!(renames(&asks).is_empty());
    }

    #[test]
    fn full_basename_uses_logical_id_once() {
        let (out, asks) = add("abc:2,F", seen(), &[("root/cur/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks)[0].1, "root/cur/abc:2,FS");
    }

    #[test]
    fn tmp_subdir_returns_noop_ok() {
        let (out, asks) = add("abc", seen(), &[("root/tmp/abc", FILE)]);
        out.unwrap();
        assert!(renames(&asks).is_empty());
    }

    #[test]
    fn an_experimental_info_section_is_refused_not_rewritten() {
        let (out, asks) = add("abc", seen(), &[("root/cur/abc:1,experimental", FILE)]);
        let err = out.unwrap_err();
        assert!(matches!(err, MaildirFlagsAddError::ForeignInfo(_)), "{err}");
        assert!(renames(&asks).is_empty());
    }

    #[test]
    fn a_keyword_without_dovecot_keywords_is_dropped() {
        let mut flags = seen();
        flags.extend_keywords(["Work"]);
        let (out, asks) = add("abc", flags, &[("root/cur/abc:2,", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/cur/abc:2,", "root/cur/abc:2,S")]);
        let id = asks
            .iter()
            .find(|ask| format!("{ask:?}").contains("dovecot"));
        assert!(id.is_none(), "{asks:?}");
    }
}

mod remove {
    use alloc::vec::Vec;

    use io_free::fs::path::FsKind;
    use io_maildir::{
        flag::{MaildirFlag, MaildirFlags, remove::*},
        options::MaildirOptions,
    };

    use crate::{
        add::{FILE, IO, maildir, renames},
        scripted::*,
    };

    /// Removes `flags` from `id` in a Maildir holding `files`, telling
    /// the outcome and the requests asked.
    fn remove(
        id: &str,
        flags: MaildirFlags,
        files: &[(&str, FsKind)],
    ) -> (Result<(), MaildirFlagsRemoveError>, Vec<Ask>) {
        let maildir = maildir();
        let options = MaildirOptions::default();
        let coroutine = maildir_flags_remove(IO, &maildir, id, &flags, &options);
        let run = tree(coroutine, &[files]);
        (run.output, run.asks)
    }

    fn flagged() -> MaildirFlags {
        MaildirFlags::from_iter([MaildirFlag::Flagged])
    }

    #[test]
    fn new_subdir_returns_noop_ok() {
        let (out, asks) = remove("abc", MaildirFlags::default(), &[("root/new/abc", FILE)]);
        out.unwrap();
        assert!(renames(&asks).is_empty());
    }

    #[test]
    fn flagged_new_entry_removing_last_flag_stays_new_with_plain_name() {
        let (out, asks) = remove("abc", flagged(), &[("root/new/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/new/abc:2,F", "root/new/abc")]);
    }

    #[test]
    fn flagged_new_entry_preserves_remaining_flags_in_cur() {
        let (out, asks) = remove("abc", flagged(), &[("root/new/abc:2,FSx", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks)[0].1, "root/cur/abc:2,Sx");
    }

    #[test]
    fn full_basename_uses_logical_id_once() {
        let (out, asks) = remove("abc:2,F", flagged(), &[("root/cur/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks)[0].1, "root/cur/abc:2,");
    }
}

mod set {
    use alloc::vec::Vec;

    use io_free::fs::path::FsKind;
    use io_maildir::{
        flag::{MaildirFlag, MaildirFlags, set::*},
        options::MaildirOptions,
    };

    use crate::{
        add::{FILE, IO, maildir, renames},
        scripted::*,
    };

    fn seen() -> MaildirFlags {
        MaildirFlags::from_iter([MaildirFlag::Seen])
    }

    /// Replaces the flags of `id` by `flags` in a Maildir holding
    /// `files`, telling the outcome and the requests asked.
    fn set(
        id: &str,
        flags: MaildirFlags,
        files: &[(&str, FsKind)],
    ) -> (Result<(), MaildirFlagsSetError>, Vec<Ask>) {
        let maildir = maildir();
        let options = MaildirOptions::default();
        let unique = unique();
        let coroutine = maildir_flags_set(IO, &maildir, id, &flags, &options, &unique);
        let run = tree(coroutine, &[files]);
        (run.output, run.asks)
    }

    #[test]
    fn cur_subdir_renames_with_the_new_flags() {
        let (out, asks) = set("abc", seen(), &[("root/cur/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/cur/abc:2,F", "root/cur/abc:2,S")]);
    }

    #[test]
    fn cur_subdir_replaces_the_letters_the_set_does_not_name() {
        let mut flags = seen();
        flags.extend_letters(['c']);
        let (out, asks) = set("abc", flags, &[("root/cur/abc:2,FXab", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks)[0].1, "root/cur/abc:2,Sc");
    }

    #[test]
    fn new_subdir_renames_into_cur() {
        let (out, asks) = set("abc", seen(), &[("root/new/abc", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/new/abc", "root/cur/abc:2,S")]);
    }

    #[test]
    fn new_subdir_without_flags_returns_noop_ok() {
        let (out, asks) = set("abc", MaildirFlags::default(), &[("root/new/abc", FILE)]);
        out.unwrap();
        assert!(renames(&asks).is_empty());
    }

    #[test]
    fn flagged_new_entry_set_empty_clears_suffix_and_stays_new() {
        let empty = MaildirFlags::default();
        let (out, asks) = set("abc", empty, &[("root/new/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/new/abc:2,F", "root/new/abc")]);
    }

    #[test]
    fn full_basename_uses_logical_id_once() {
        let (out, asks) = set("abc:2,F", seen(), &[("root/cur/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks)[0].1, "root/cur/abc:2,S");
    }

    #[test]
    fn tmp_subdir_returns_noop_ok() {
        let (out, asks) = set("abc", seen(), &[("root/tmp/abc", FILE)]);
        out.unwrap();
        assert!(renames(&asks).is_empty());
    }
}
