//! # Info separator
//!
//! A store reads and writes names with its own info separator.

#![cfg(feature = "std")]

use std::{fs, path::Path};

use io_maildir::{
    client::{MaildirClient, std::MaildirClientStd},
    entry::{locate::MaildirEntryLocateOutput, store::MaildirEntryStoreOutput},
    flag::{MaildirFlag, MaildirFlags},
    maildir::{Maildir, MaildirSubdir},
};
use tempfile::tempdir;

/// A store holding the Maildirs `inbox` and `archive`, read with the
/// info separator `separator`.
fn store_at(root: &Path, separator: char) -> (MaildirClientStd, Maildir, Maildir) {
    for subdir in ["cur", "new", "tmp"] {
        fs::create_dir_all(root.join("inbox").join(subdir)).unwrap();
        fs::create_dir_all(root.join("archive").join(subdir)).unwrap();
    }

    let mut client = MaildirClientStd::new(root.to_string_lossy().into_owned());
    client.store.separator = separator;
    let inbox = client.maildir_load("inbox").unwrap();
    let archive = client.maildir_load("archive").unwrap();

    (client, inbox, archive)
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
    let (mut client, inbox, archive) = store_at(root, ';');

    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
    let MaildirEntryStoreOutput { id, .. } = client
        .entry_store(&inbox, MaildirSubdir::Cur, &seen, b"\r\n".to_vec())
        .unwrap();
    assert_eq!(names(root, "inbox/cur"), [format!("{id};2,S")]);

    let entries = client.entry_list(&inbox).unwrap();
    let entry = entries.first().unwrap();
    assert_eq!(entry.id(), Some(id.as_str()));
    assert_eq!(entry.flags().to_string(), "S");

    let flagged = MaildirFlags::from_iter([MaildirFlag::Flagged]);
    client.flags_add(&inbox, &id, &flagged).unwrap();
    assert_eq!(names(root, "inbox/cur"), [format!("{id};2,FS")]);

    let copy = client.entry_copy(&id, &inbox, &archive, None).unwrap();
    assert_eq!(names(root, "archive/cur"), [format!("{copy};2,FS")]);

    let read = client.entry_get(&archive, &copy).unwrap();
    assert_eq!(read.id(), Some(copy.as_str()));
    assert_eq!(read.flags().to_string(), "FS");
}

#[test]
fn a_name_is_split_at_the_separator_of_its_store_alone() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let (mut semicolon, inbox, _) = store_at(root, ';');
    fs::write(root.join("inbox/cur/1.host;2,S"), b"\r\n").unwrap();

    let MaildirEntryLocateOutput { path, flags, .. } =
        semicolon.entry_locate(&inbox, "1.host").unwrap();
    assert_eq!(path.file_name(), Some("1.host;2,S"));
    assert_eq!(flags.to_string(), "S");

    let (mut colon, inbox, _) = store_at(root, ':');
    assert!(colon.entry_locate(&inbox, "1.host").is_err());
    let entries = colon.entry_list(&inbox).unwrap();
    assert_eq!(entries.first().unwrap().id(), Some("1.host;2,S"));
}

#[cfg(unix)]
#[test]
fn a_store_off_the_colon_takes_no_backslash_nor_colon_in_a_name() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let (mut client, inbox, _) = store_at(root, ';');
    fs::write(root.join("inbox/cur/a\\b;2,S"), b"\r\n").unwrap();

    assert!(client.maildir_create("inbox\\cur").is_err());
    assert!(client.maildir_load("..\\inbox").is_err());
    assert!(client.entry_locate(&inbox, "a\\b").is_err());
    assert_eq!(names(root, "").len(), 2);

    let (mut client, inbox, _) = store_at(root, ':');
    assert!(client.entry_locate(&inbox, "a\\b;2,S").is_ok());
}
