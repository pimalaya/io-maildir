//! # Flag regression tests
//!
//! Covers the new to cur transition a flag write owes an entry that is
//! still in the new subdirectory, where a Maildir name has no info
//! suffix to hold a flag.

#![cfg(all(feature = "client", feature = "std"))]

mod on_disk;

use std::fs;

use io_maildir::{
    client::MaildirRun,
    entry::MaildirUnique,
    flag::{MaildirFlag, MaildirFlags},
    maildir::Maildir,
    path::MaildirFsPath,
};
use tempfile::tempdir;

use crate::on_disk::OnDisk;

fn setup(disk: &mut OnDisk) -> Maildir {
    disk.app
        .maildir_create(&disk.session, "inbox")
        .expect("create inbox");
    disk.app
        .maildir_load(&disk.session, "inbox")
        .expect("load inbox")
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
    fs::write(fresh.as_str(), b"A").unwrap();
    fs::write(other.as_str(), b"B").unwrap();

    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
    let added =
        disk.app
            .maildir_flags_add(&disk.session, &inbox, "abc", &seen, MaildirUnique::draw());

    assert!(added.is_err(), "the write replaced another entry");
    assert_eq!(fs::read(other.as_str()).unwrap(), b"B");
    assert_eq!(fs::read(fresh.as_str()).unwrap(), b"A");
}
