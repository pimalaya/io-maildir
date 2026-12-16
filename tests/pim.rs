//! # PIM
//!
//! The io-pim binding, its capabilities driven by hand over an in-memory
//! tree of files.

#![cfg(feature = "pim")]

extern crate alloc;

mod scripted;

use alloc::{string::String, vec::Vec};

use io_free::io::Io;
use io_fs::Fs;
use io_maildir::{
    options::MaildirOptions, path::MaildirFsPath, pim::MaildirPimBackend, store::MaildirStore,
};
use io_pim::{
    error::PimError,
    mail::{
        envelope::PimEnvelopeList,
        flag::{PimFlag, PimFlagOp, PimFlagWrite},
        mailbox::{PimMailboxCreate, PimMailboxDelete, PimMailboxList},
        message::{PimMessageGet, PimMessageMove},
    },
};

use crate::scripted::*;

const IO: Io<Fs> = Io::new();

fn backend(maildirpp: bool) -> MaildirPimBackend {
    let store = MaildirStore {
        root: MaildirFsPath::from("m"),
        maildirpp,
        separator: ':',
    };
    MaildirPimBackend {
        store,
        options: MaildirOptions::default(),
    }
}

/// A store holding `INBOX`, `Work` and `Work/Sub`; `INBOX` holds a seen
/// message, an undated one and a file with no header field.
const STORE: &[(&str, &[u8])] = &[
    (
        "m/INBOX/cur/1.a.host:2,S",
        b"Subject: one\r\nDate: Tue, 24 Nov 2026 10:00:00 +0000\r\n\r\nhi",
    ),
    ("m/INBOX/cur/2.a.host:2,", b"Subject: two\r\n\r\nhi"),
    ("m/INBOX/new/3.a.host", b"no header\r\n"),
    ("m/INBOX/tmp/", b""),
    ("m/Work/cur/", b""),
    ("m/Work/new/", b""),
    ("m/Work/tmp/", b""),
    ("m/Work/Sub/cur/", b""),
    ("m/Work/Sub/new/", b""),
    ("m/Work/Sub/tmp/", b""),
];

fn refused<T>(result: Result<T, PimError>) -> (&'static str, String) {
    match result {
        Ok(_) => panic!("expected a refusal"),
        Err(err) => (err.code.name(), err.text),
    }
}

#[test]
fn a_level_maildir_cannot_hold_is_refused_before_any_io() {
    let level = |maildirpp, name| refused(backend(maildirpp).level(name)).1;
    let reserved = "Maildir folder name `cur` is reserved: it names a Maildir subdirectory";
    assert_eq!(reserved, level(false, "cur"));
    let hidden = "Maildir folder name `.x` must not start with a dot: it would be hidden";
    assert_eq!(hidden, level(false, ".x"));
    let dotted = "Maildir++ folder name `a.b` must not hold a dot: it delimits the hierarchy";
    assert_eq!(dotted, level(true, "a.b"));
    assert!(backend(false).level("a.b").is_ok());
}

#[test]
fn a_listing_names_the_root_after_the_inbox_and_sorts_by_name() {
    let run = disk(backend(false).mailbox_list(IO, false), STORE);
    let Ok(listed) = run.output else {
        panic!("the Maildirs were not listed");
    };
    let names = Vec::from_iter(listed.mailboxes.iter().map(|m| m.name.as_str()));
    assert_eq!(vec!["INBOX", "Work", "Work/Sub"], names);
    let roles = Vec::from_iter(listed.mailboxes.iter().map(|m| m.role.is_some()));
    assert_eq!(vec![true, false, false], roles);
}

#[test]
fn a_creation_onto_a_folder_is_a_duplicate_under_a_missing_parent_not_found() {
    let mut backend = backend(false);
    let run = disk(backend.mailbox_create(IO, "Sub", Some("Work")), STORE);
    let duplicate = refused(run.output);
    assert_eq!("mailbox-duplicate", duplicate.0);
    assert!(run.asks.iter().all(|ask| !matches!(ask, Ask::DirCreate(_))));

    let run = disk(backend.mailbox_create(IO, "Sub", Some("Nope")), STORE);
    assert_eq!("mailbox-not-found", refused(run.output).0);
}

#[test]
fn a_deletion_of_a_maildir_holding_others_is_refused_naming_them() {
    let run = disk(backend(false).mailbox_delete(IO, "Work"), STORE);
    let text = String::from("Cannot delete Maildir `Work`: it holds `Work/Sub`; delete them first");
    assert_eq!(("backend", text), refused(run.output));
    assert!(run.asks.iter().all(|ask| !matches!(ask, Ask::DirRemove(_))));
}

/// The total counts every file, the headerless one an item error of the
/// first page only, the dated before the undated.
#[test]
fn a_listing_pages_the_envelopes_and_errs_on_the_first_page_only() {
    let mut backend = backend(false);
    let run = disk(backend.envelope_list(IO, "inbox", 1, Some(1), false), STORE);
    let Ok(first) = run.output else {
        panic!("the envelopes were not listed");
    };
    let ids = Vec::from_iter(first.envelopes.iter().map(|e| e.id.as_str()));
    assert_eq!(
        (vec!["1.a.host"], true, Some(3)),
        (ids, first.more, first.total)
    );
    let flags = Vec::from_iter(first.envelopes[0].flags.iter().map(|f| f.raw.as_str()));
    assert_eq!(vec!["\\Seen"], flags);
    let errors = Vec::from_iter(first.errors.iter().map(|(id, err)| {
        (
            id.clone().unwrap_or_default(),
            err.code.name(),
            err.text.clone(),
        )
    }));
    let text = String::from("Cannot parse the message: it holds no header field");
    let headerless = (String::from("3.a.host"), "message-unreadable", text);
    assert_eq!(vec![headerless], errors);

    let run = disk(backend.envelope_list(IO, "inbox", 2, Some(1), false), STORE);
    let Ok(second) = run.output else {
        panic!("the envelopes were not listed");
    };
    let ids = Vec::from_iter(second.envelopes.iter().map(|e| e.id.as_str()));
    assert_eq!((vec!["2.a.host"], false), (ids, second.more));
    assert!(second.errors.is_empty());
}

#[test]
fn a_message_the_maildir_does_not_hold_is_not_found_in_it() {
    let mut backend = backend(false);
    let run = disk(backend.message_get(IO, "Work", "1.a.host", false), STORE);
    let text = String::from("Message `1.a.host` not found in Maildir `Work`");
    assert_eq!(("message-not-found", text), refused(run.output));

    let run = disk(backend.message_get(IO, "Nope", "1.a.host", false), STORE);
    assert_eq!("mailbox-not-found", refused(run.output).0);
}

/// Each entry is written once, each unknown id an item error once, every
/// id located before the first write.
#[test]
fn a_flag_write_reaches_each_entry_once_and_misses_the_unknown_once() {
    let mut backend = backend(false);
    let ids = ["2.a.host", "x", "2.a.host", "x"];
    let flags = [PimFlag::from_raw("\\Flagged")];
    let run = disk(
        backend.flag_write(IO, "INBOX", &ids, &flags, PimFlagOp::Add),
        STORE,
    );
    let Ok(written) = run.output else {
        panic!("the flags were not written");
    };
    assert_eq!((1, 1), (written.count, written.errors.len()));
    let (id, err) = &written.errors[0];
    assert_eq!(Some("x"), id.as_deref());
    assert_eq!("message-not-found", err.code.name());
    let renamed = Vec::from_iter(run.asks.iter().filter_map(|ask| match ask {
        Ask::Rename(from, to) => Some((from.as_str(), to.as_str())),
        _ => None,
    }));
    let expected = ("m/INBOX/cur/2.a.host:2,", "m/INBOX/cur/2.a.host:2,F");
    assert_eq!(vec![expected], renamed);
}

#[test]
fn a_move_within_one_maildir_moves_nothing_and_keeps_the_ids() {
    let mut backend = backend(false);
    let run = disk(
        backend.message_move(IO, "INBOX", "inbox", &["1.a.host", "x"]),
        STORE,
    );
    let Ok(moved) = run.output else {
        panic!("the move failed");
    };
    assert_eq!((1, 1), (moved.count, moved.errors.len()));
    let wrote = |ask: &Ask| {
        matches!(
            ask,
            Ask::Rename(..) | Ask::FileCopy(..) | Ask::FileRemove(_)
        )
    };
    assert!(!run.asks.iter().any(wrote));
}
