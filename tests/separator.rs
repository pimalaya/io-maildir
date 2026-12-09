//! # Info separator
//!
//! A store reads and writes names with its own info separator.

#![cfg(all(feature = "client", feature = "std"))]

mod on_disk;

use std::{fs, path::Path};

use io_maildir::{
    client::MaildirRun,
    entry::MaildirUnique,
    entry::{locate::MaildirEntryLocateOutput, store::MaildirEntryStoreOutput},
    flag::{MaildirFlag, MaildirFlags},
    maildir::{Maildir, MaildirSubdir},
};
use tempfile::tempdir;

use crate::on_disk::OnDisk;

/// A store holding the Maildirs `inbox` and `archive`, read with the
/// info separator `separator`.
fn store_at(root: &Path, separator: char) -> (OnDisk, Maildir, Maildir) {
    for subdir in ["cur", "new", "tmp"] {
        fs::create_dir_all(root.join("inbox").join(subdir)).unwrap();
        fs::create_dir_all(root.join("archive").join(subdir)).unwrap();
    }

    let mut disk = OnDisk::new(root.to_string_lossy().into_owned());
    disk.session.store.separator = separator;
    let inbox = disk.app.maildir_load(&disk.session, "inbox").unwrap();
    let archive = disk.app.maildir_load(&disk.session, "archive").unwrap();

    (disk, inbox, archive)
}

fn names(root: &Path, dir: &str) -> Vec<String> {
    let entries = fs::read_dir(root.join(dir)).unwrap();
    entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[test]
fn a_store_writes_and_reads_its_own_separator() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let (mut disk, inbox, archive) = store_at(root, ';');

    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
    let MaildirEntryStoreOutput { id, .. } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &inbox,
            MaildirSubdir::Cur,
            &seen,
            b"\r\n".to_vec(),
            MaildirUnique::draw(),
        )
        .unwrap();
    assert_eq!(names(root, "inbox/cur"), [format!("{id};2,S")]);

    let entries = disk.app.maildir_entry_list(&inbox).unwrap();
    let entry = entries.first().unwrap();
    assert_eq!(entry.id(), Some(id.as_str()));
    assert_eq!(entry.flags().to_string(), "S");

    let flagged = MaildirFlags::from_iter([MaildirFlag::Flagged]);
    disk.app
        .maildir_flags_add(&disk.session, &inbox, &id, &flagged, MaildirUnique::draw())
        .unwrap();
    assert_eq!(names(root, "inbox/cur"), [format!("{id};2,FS")]);

    let copy = disk
        .app
        .maildir_entry_copy(
            &disk.session,
            &id,
            &inbox,
            &archive,
            None,
            MaildirUnique::draw(),
        )
        .unwrap();
    assert_eq!(names(root, "archive/cur"), [format!("{copy};2,FS")]);

    let read = disk
        .app
        .maildir_entry_get(&disk.session, &archive, &copy)
        .unwrap();
    assert_eq!(read.id(), Some(copy.as_str()));
    assert_eq!(read.flags().to_string(), "FS");
}

#[test]
fn a_name_is_split_at_the_separator_of_its_store_alone() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let (mut semicolon, inbox, _) = store_at(root, ';');
    fs::write(root.join("inbox/cur/1.host;2,S"), b"\r\n").unwrap();

    let MaildirEntryLocateOutput { path, flags, .. } = semicolon
        .app
        .maildir_entry_locate(&inbox, "1.host")
        .unwrap();
    assert_eq!(path.file_name(), Some("1.host;2,S"));
    assert_eq!(flags.to_string(), "S");

    let (mut colon, inbox, _) = store_at(root, ':');
    assert!(colon.app.maildir_entry_locate(&inbox, "1.host").is_err());
    let entries = colon.app.maildir_entry_list(&inbox).unwrap();
    assert_eq!(entries.first().unwrap().id(), Some("1.host;2,S"));
}

#[cfg(unix)]
#[test]
fn a_store_off_the_colon_takes_no_backslash_nor_colon_in_a_name() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let (mut disk, inbox, _) = store_at(root, ';');
    fs::write(root.join("inbox/cur/a\\b;2,S"), b"\r\n").unwrap();

    assert!(
        disk.app
            .maildir_create(&disk.session, "inbox\\cur")
            .is_err()
    );
    assert!(disk.app.maildir_load(&disk.session, "..\\inbox").is_err());
    assert!(disk.app.maildir_entry_locate(&inbox, "a\\b").is_err());
    assert_eq!(names(root, "").len(), 2);

    let (mut disk, inbox, _) = store_at(root, ':');
    assert!(disk.app.maildir_entry_locate(&inbox, "a\\b;2,S").is_ok());
}
