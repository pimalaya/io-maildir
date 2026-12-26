//! # PIM
//!
//! The io-pim binding, its capabilities driven by hand over an in-memory
//! tree of files.

#![cfg(feature = "pim")]

extern crate alloc;

mod scripted;

use alloc::{string::String, vec::Vec};

use io_free::io::Io;
use io_maildir::{
    options::MaildirOptions, path::MaildirFsPath, pim::MaildirPimConfig, store::MaildirStore,
};
use io_pim::{
    error::PimError,
    mail::{
        envelope::{PimEnvelopeList, PimEnvelopeListParams},
        flag::{PimFlag, PimFlagOp, PimFlagWrite, PimFlagWriteParams},
        mailbox::{
            PimMailboxCreate, PimMailboxCreateParams, PimMailboxDelete, PimMailboxDeleteParams,
            PimMailboxList, PimMailboxListParams,
        },
        message::{PimMessageCopyParams, PimMessageGet, PimMessageGetParams, PimMessageMove},
    },
};

use crate::scripted::*;

const IO: Io<Hand> = Io::new();

fn backend(maildirpp: bool) -> MaildirPimConfig {
    let store = MaildirStore {
        root: MaildirFsPath::from("m"),
        maildirpp,
        separator: ':',
    };
    MaildirPimConfig {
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
    let params = PimMailboxListParams {
        counts: false,
        aliases: &[],
    };
    let run = disk(backend(false).mailbox_list(IO, &mut (), &params), STORE);
    let Ok(listed) = run.output else {
        panic!("the Maildirs were not listed");
    };
    let names = Vec::from_iter(listed.mailboxes.iter().map(|m| m.name.as_str()));
    assert_eq!(vec!["INBOX", "Work", "Work/Sub"], names);
    let roles = Vec::from_iter(listed.mailboxes.iter().map(|m| m.role.is_some()));
    assert_eq!(vec![true, false, false], roles);
    assert!(listed.aliases.is_empty());
}

/// Each alias resolves to the id its Maildir is listed under, `inbox`
/// included; one naming no Maildir is left out.
#[test]
fn a_listing_resolves_each_alias_to_its_maildir_leaving_a_missing_one_out() {
    let params = PimMailboxListParams {
        counts: false,
        aliases: &["inbox", "Work/Sub", "Nope"],
    };
    let run = disk(backend(false).mailbox_list(IO, &mut (), &params), STORE);
    let Ok(listed) = run.output else {
        panic!("the Maildirs were not listed");
    };
    let id = |name: &str| {
        let mailbox = listed.mailboxes.iter().find(|m| m.name == name);
        mailbox.map(|m| m.id.clone()).unwrap()
    };
    let expected = vec![
        (String::from("inbox"), id("INBOX")),
        (String::from("Work/Sub"), id("Work/Sub")),
    ];
    assert_eq!(expected, listed.aliases);
}

#[test]
fn a_creation_onto_a_folder_is_a_duplicate_under_a_missing_parent_not_found() {
    let backend = backend(false);
    let params = PimMailboxCreateParams {
        name: "Sub",
        parent: Some("Work"),
    };
    let run = disk(backend.mailbox_create(IO, &mut (), &params), STORE);
    let duplicate = refused(run.output);
    assert_eq!("mailbox-duplicate", duplicate.0);
    assert!(run.asks.iter().all(|ask| !matches!(ask, Ask::DirCreate(_))));

    let params = PimMailboxCreateParams {
        name: "Sub",
        parent: Some("Nope"),
    };
    let run = disk(backend.mailbox_create(IO, &mut (), &params), STORE);
    assert_eq!("mailbox-not-found", refused(run.output).0);
}

#[test]
fn a_deletion_of_a_maildir_holding_others_is_refused_naming_them() {
    let params = PimMailboxDeleteParams { mailbox: "Work" };
    let run = disk(backend(false).mailbox_delete(IO, &mut (), &params), STORE);
    let text = String::from("Cannot delete Maildir `Work`: it holds `Work/Sub`; delete them first");
    assert_eq!(("backend", text), refused(run.output));
    assert!(run.asks.iter().all(|ask| !matches!(ask, Ask::DirRemove(_))));
}

/// Page `page` of one envelope of the inbox.
fn page(page: u32) -> PimEnvelopeListParams<'static> {
    PimEnvelopeListParams {
        mailbox: "inbox",
        page,
        size: Some(1),
        attachment: false,
    }
}

/// The total counts every file, the headerless one an item error of the
/// first page only, the dated before the undated.
#[test]
fn a_listing_pages_the_envelopes_and_errs_on_the_first_page_only() {
    let backend = backend(false);
    let params = page(1);
    let run = disk(backend.envelope_list(IO, &mut (), &params), STORE);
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

    let params = page(2);
    let run = disk(backend.envelope_list(IO, &mut (), &params), STORE);
    let Ok(second) = run.output else {
        panic!("the envelopes were not listed");
    };
    let ids = Vec::from_iter(second.envelopes.iter().map(|e| e.id.as_str()));
    assert_eq!((vec!["2.a.host"], false), (ids, second.more));
    assert!(second.errors.is_empty());
}

/// The item error of `errors`: its id, code, text and causes.
fn item(errors: &[(Option<String>, PimError)]) -> (&str, &'static str, &str, Vec<&str>) {
    let [(id, err)] = errors else {
        panic!("expected one item error, got {}", errors.len());
    };
    let sources = Vec::from_iter(err.sources.iter().map(String::as_str));
    let id = id.as_deref().unwrap_or_default();
    (id, err.code.name(), &err.text, sources)
}

/// An unreadable message or folder tells what the host refused and why.
#[test]
fn an_unreadable_message_or_folder_tells_its_reason() {
    let backend = backend(false);
    let denied = "Permission denied on path";

    let message = "m/INBOX/cur/1.a.host:2,S";
    let files = [STORE[0], ("m/INBOX/new/", b""), ("m/INBOX/tmp/", b"")];
    let params = PimEnvelopeListParams {
        size: None,
        ..page(1)
    };
    let mut session = ();
    let run = backend.envelope_list(IO, &mut session, &params);
    let listed = disk_denying(run, &files, Some(message)).output;
    let Ok(listed) = listed else {
        panic!("the envelopes were not listed");
    };
    let request = "Maildir filesystem request on m/INBOX/cur/1.a.host:2,S failed";
    let text = "Cannot read the message file";
    let expected = (
        "1.a.host",
        "message-unreadable",
        text,
        vec![request, denied],
    );
    assert_eq!(expected, item(&listed.errors));

    let params = PimMailboxListParams {
        counts: false,
        aliases: &[],
    };
    let run = backend.mailbox_list(IO, &mut session, &params);
    let Ok(listed) = disk_denying(run, STORE, Some("m/Work")).output else {
        panic!("the Maildirs were not listed");
    };
    let request = "Maildir filesystem request on m/Work failed";
    let text = "Cannot read the Maildir folder";
    let expected = ("m/Work", "mailbox-unreadable", text, vec![request, denied]);
    assert_eq!(expected, item(&listed.errors));
}

#[test]
fn a_message_the_maildir_does_not_hold_is_not_found_in_it() {
    let backend = backend(false);
    let params = |mailbox| PimMessageGetParams {
        mailbox,
        id: "1.a.host",
        seen: false,
    };
    let run = disk(backend.message_get(IO, &mut (), &params("Work")), STORE);
    let text = String::from("Message `1.a.host` not found in Maildir `Work`");
    assert_eq!(("message-not-found", text), refused(run.output));

    let run = disk(backend.message_get(IO, &mut (), &params("Nope")), STORE);
    assert_eq!("mailbox-not-found", refused(run.output).0);
}

/// Each entry is written once, each unknown id an item error once, every
/// id located before the first write.
#[test]
fn a_flag_write_reaches_each_entry_once_and_misses_the_unknown_once() {
    let backend = backend(false);
    let ids = ["2.a.host", "x", "2.a.host", "x"];
    let flags = [PimFlag::from_raw("\\Flagged")];
    let params = PimFlagWriteParams {
        mailbox: "INBOX",
        ids: &ids,
        flags: &flags,
        op: PimFlagOp::Add,
    };
    let run = disk(backend.flag_write(IO, &mut (), &params), STORE);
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
    let backend = backend(false);
    let params = PimMessageCopyParams {
        from: "INBOX",
        to: "inbox",
        ids: &["1.a.host", "x"],
    };
    let run = disk(backend.message_move(IO, &mut (), &params), STORE);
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
