//! # Flag regression tests
//!
//! Covers the new to cur transition a flag write owes an entry that is
//! still in the new subdirectory, where a Maildir name has no info
//! suffix to hold a flag.

#![cfg(feature = "std")]

use std::path::Path;

use io_maildir::{
    client::{MaildirClient, std::MaildirClientStd},
    entry::{locate::MaildirEntryLocateOutput, store::MaildirEntryStoreOutput},
    flag::{MaildirFlag, MaildirFlags},
    maildir::{Maildir, MaildirSubdir},
    path::MaildirFsPath,
};
use tempfile::tempdir;

fn eml() -> Vec<u8> {
    [
        "From: io-maildir test <test@example.org>",
        "To: io-maildir test <test@example.org>",
        "Subject: flag fix test",
        "Date: Thu, 01 Jan 2026 00:00:00 +0000",
        "",
        "body",
    ]
    .join("\r\n")
    .into_bytes()
}

fn setup(client: &mut MaildirClientStd) -> Maildir {
    client.maildir_create("inbox").expect("create inbox");
    client.maildir_load("inbox").expect("load inbox")
}

#[test]
fn adding_a_flag_moves_the_entry_out_of_new() {
    let _ = env_logger::try_init();
    let dir = tempdir().unwrap();
    let root = MaildirFsPath::new(dir.path().to_string_lossy().into_owned());

    let mut client = MaildirClientStd::new(root);
    let inbox = setup(&mut client);

    let MaildirEntryStoreOutput { id, path } = client
        .entry_store(&inbox, MaildirSubdir::New, &MaildirFlags::default(), eml())
        .expect("store message in new");
    assert_eq!(path, inbox.new().join(&id));

    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
    client.flags_add(&inbox, &id, &seen).expect("add seen flag");

    assert!(
        !Path::new(path.as_str()).exists(),
        "the entry must leave new once it carries a flag",
    );
    let moved = inbox.cur().join(&format!("{id}:2,S"));
    assert!(
        Path::new(moved.as_str()).exists(),
        "the entry must land in cur under its flags, got no {moved}",
    );

    // The id is what a caller stored, so it has to survive the move.
    let MaildirEntryLocateOutput {
        path: located,
        subdir,
        flags,
    } = client
        .entry_locate(&inbox, &id)
        .expect("locate moved entry");
    assert_eq!(located, moved);
    assert_eq!(subdir, MaildirSubdir::Cur);
    assert!(flags.contains(&MaildirFlag::Seen));
}

#[test]
fn removing_an_absent_flag_leaves_the_entry_in_new() {
    let _ = env_logger::try_init();
    let dir = tempdir().unwrap();
    let root = MaildirFsPath::new(dir.path().to_string_lossy().into_owned());

    let mut client = MaildirClientStd::new(root);
    let inbox = setup(&mut client);

    let MaildirEntryStoreOutput { id, path } = client
        .entry_store(&inbox, MaildirSubdir::New, &MaildirFlags::default(), eml())
        .expect("store message in new");

    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
    client
        .flags_remove(&inbox, &id, &seen)
        .expect("remove seen flag");

    assert!(
        Path::new(path.as_str()).exists(),
        "a write that clears nothing must leave the entry unread in new",
    );
    let MaildirEntryLocateOutput { subdir, .. } =
        client.entry_locate(&inbox, &id).expect("locate entry");
    assert_eq!(subdir, MaildirSubdir::New);
}

/// A flag write renaming an entry onto a name another entry holds fails
/// instead of replacing that entry: here `new/abc` and `cur/abc:2,S`,
/// two files under one unique name, and adding Seen to the first would
/// rename it onto the second.
#[test]
fn a_flag_write_replaces_no_other_entry() {
    let _ = env_logger::try_init();
    let dir = tempdir().unwrap();
    let root = MaildirFsPath::new(dir.path().to_string_lossy().into_owned());

    let mut client = MaildirClientStd::new(root);
    let inbox = setup(&mut client);

    let fresh = inbox.new().join("abc");
    let other = inbox.cur().join("abc:2,S");
    std::fs::write(fresh.as_str(), b"A").unwrap();
    std::fs::write(other.as_str(), b"B").unwrap();

    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
    let added = client.flags_add(&inbox, "abc", &seen);

    assert!(added.is_err(), "the write replaced another entry");
    assert_eq!(std::fs::read(other.as_str()).unwrap(), b"B");
    assert_eq!(std::fs::read(fresh.as_str()).unwrap(), b"A");
}
