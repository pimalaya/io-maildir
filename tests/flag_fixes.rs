//! # Flag regression tests
//!
//! Covers the new to cur transition a flag write owes an entry that is
//! still in the new subdirectory, where a Maildir name has no info
//! suffix to hold a flag.

#![cfg(all(feature = "client", feature = "std"))]

mod on_disk;

use std::path::Path;

use io_maildir::{
    client::MaildirRun,
    entry::MaildirUnique,
    entry::{locate::MaildirEntryLocateOutput, store::MaildirEntryStoreOutput},
    flag::{MaildirFlag, MaildirFlags},
    maildir::{Maildir, MaildirSubdir},
    path::MaildirFsPath,
};
use tempfile::tempdir;

use crate::on_disk::OnDisk;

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

fn setup(disk: &mut OnDisk) -> Maildir {
    disk.app
        .maildir_create(&disk.session, "inbox")
        .expect("create inbox");
    disk.app
        .maildir_load(&disk.session, "inbox")
        .expect("load inbox")
}

#[test]
fn adding_a_flag_moves_the_entry_out_of_new() {
    let _ = env_logger::try_init();
    let dir = tempdir().unwrap();
    let root = MaildirFsPath::new(dir.path().to_string_lossy().into_owned());

    let mut disk = OnDisk::new(root);
    let inbox = setup(&mut disk);

    let MaildirEntryStoreOutput { id, path } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &inbox,
            MaildirSubdir::New,
            &MaildirFlags::default(),
            eml(),
            MaildirUnique::draw(),
        )
        .expect("store message in new");
    assert_eq!(path, inbox.new().join(&id));

    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
    disk.app
        .maildir_flags_add(&disk.session, &inbox, &id, &seen, MaildirUnique::draw())
        .expect("add seen flag");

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
    } = disk
        .app
        .maildir_entry_locate(&inbox, &id)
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

    let mut disk = OnDisk::new(root);
    let inbox = setup(&mut disk);

    let MaildirEntryStoreOutput { id, path } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &inbox,
            MaildirSubdir::New,
            &MaildirFlags::default(),
            eml(),
            MaildirUnique::draw(),
        )
        .expect("store message in new");

    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
    disk.app
        .maildir_flags_remove(&disk.session, &inbox, &id, &seen)
        .expect("remove seen flag");

    assert!(
        Path::new(path.as_str()).exists(),
        "a write that clears nothing must leave the entry unread in new",
    );
    let MaildirEntryLocateOutput { subdir, .. } = disk
        .app
        .maildir_entry_locate(&inbox, &id)
        .expect("locate entry");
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

    let mut disk = OnDisk::new(root);
    let inbox = setup(&mut disk);

    let fresh = inbox.new().join("abc");
    let other = inbox.cur().join("abc:2,S");
    std::fs::write(fresh.as_str(), b"A").unwrap();
    std::fs::write(other.as_str(), b"B").unwrap();

    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
    let added =
        disk.app
            .maildir_flags_add(&disk.session, &inbox, "abc", &seen, MaildirUnique::draw());

    assert!(added.is_err(), "the write replaced another entry");
    assert_eq!(std::fs::read(other.as_str()).unwrap(), b"B");
    assert_eq!(std::fs::read(fresh.as_str()).unwrap(), b"A");
}
