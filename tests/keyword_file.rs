//! # Keyword file
//!
//! How the dovecot-keywords file is read and rewritten on a real disk.

#![cfg(feature = "std")]

use std::{fs, path::Path};

use io_maildir::{
    client::{MaildirClient, std::MaildirClientStd},
    flag::{MaildirFlag, MaildirFlags},
    maildir::{Maildir, MaildirSubdir},
};
use tempfile::tempdir;

/// A root Maildir whose `dovecot-keywords` file holds `table`, and a
/// client resolving keywords through it.
fn store_with(root: &Path, table: &[u8]) -> (MaildirClientStd, Maildir) {
    for subdir in ["cur", "new", "tmp"] {
        fs::create_dir_all(root.join(subdir)).unwrap();
    }
    fs::write(root.join("dovecot-keywords"), table).unwrap();

    let mut client = MaildirClientStd::new(root.to_string_lossy().into_owned());
    client.options.dovecot_keywords = true;
    let maildir = client.maildir_load("").unwrap();

    (client, maildir)
}

fn keyword(name: &str) -> MaildirFlags {
    MaildirFlags::from_iter([MaildirFlag::keyword(name)])
}

fn names(root: &Path, subdir: &str) -> Vec<String> {
    let entries = fs::read_dir(root.join(subdir)).unwrap();
    entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[test]
fn a_new_keyword_keeps_the_lines_beyond_the_letters() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let (mut client, maildir) = store_with(root, b"0 $Junk\n26 Beyond\n30 Far\n");

    client
        .entry_store(
            &maildir,
            MaildirSubdir::Cur,
            &keyword("Work"),
            b"\r\n".to_vec(),
        )
        .unwrap();

    let table = fs::read_to_string(root.join("dovecot-keywords")).unwrap();
    assert_eq!(table, "0 $Junk\n26 Beyond\n30 Far\n1 Work\n");
    assert!(names(root, "tmp").is_empty());
}

#[test]
fn a_file_that_does_not_parse_is_not_rewritten() {
    let files: [&[u8]; 2] = [b"0 \xff\xfe\n", b"0 $Junk\nnot a slot\n"];

    for file in files {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let (mut client, maildir) = store_with(root, file);
        fs::write(root.join("cur/1.host:2,a"), b"\r\n").unwrap();

        let stored = client.entry_store(
            &maildir,
            MaildirSubdir::Cur,
            &keyword("Work"),
            b"\r\n".to_vec(),
        );
        assert!(stored.is_err());
        let added = client.flags_add(&maildir, "1.host", &keyword("Work"));
        assert!(added.is_err());

        assert_eq!(fs::read(root.join("dovecot-keywords")).unwrap(), file);
        assert_eq!(names(root, "cur"), ["1.host:2,a"]);
        assert!(names(root, "tmp").is_empty());
    }
}

#[test]
fn a_file_holding_a_stray_line_still_names_its_keywords() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let (mut client, maildir) = store_with(root, b"0 $Junk\nnot a slot\n");
    fs::write(root.join("cur/1.host:2,a"), b"\r\n").unwrap();

    let entry = client.entry_get(&maildir, "1.host").unwrap();
    let flags: Vec<&MaildirFlag> = entry.flags().iter().collect();
    assert_eq!(flags, [&MaildirFlag::keyword("$Junk")]);
}

#[test]
fn a_copy_into_a_file_that_does_not_parse_delivers_nothing() {
    let dir = tempdir().unwrap();
    let (mut client, source) = store_with(&dir.path().join("A"), b"0 $Important\n");
    let (_, target) = store_with(&dir.path().join("B"), b"0 $Junk\nnot a slot\n");
    fs::write(dir.path().join("A/cur/1.host:2,Sa"), b"\r\n").unwrap();

    let copied = client.entry_copy("1.host", &source, &target, None);
    assert!(copied.is_err());
    let moved = client.entry_move("1.host", &source, &target, None);
    assert!(moved.is_err());

    assert_eq!(names(&dir.path().join("A"), "cur"), ["1.host:2,Sa"]);
    assert!(names(&dir.path().join("B"), "cur").is_empty());
    assert!(names(&dir.path().join("B"), "tmp").is_empty());
}

/// The source's file names the keywords a transfer carries: one that
/// cannot be read refuses the transfer, where reading it as empty
/// landed the entry stripped of its keywords.
#[test]
#[cfg(unix)]
fn a_copy_out_of_a_file_that_cannot_be_read_delivers_nothing() {
    use std::{fs::Permissions, os::unix::fs::PermissionsExt};

    let dir = tempdir().unwrap();
    let root = dir.path().join("A");
    let (mut client, source) = store_with(&root, b"0 $Important\n");
    let (_, target) = store_with(&dir.path().join("B"), b"0 $Junk\n");
    fs::write(root.join("cur/1.host:2,Sa"), b"\r\n").unwrap();
    fs::write(root.join("cur/2.host:2,S"), b"\r\n").unwrap();

    let sidecar = root.join("dovecot-keywords");
    fs::set_permissions(&sidecar, Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&sidecar).is_ok() {
        return;
    }

    let copied = client.entry_copy("1.host", &source, &target, None);
    assert!(copied.is_err());
    let moved = client.entry_move("1.host", &source, &target, None);
    assert!(moved.is_err());

    assert!(names(&root, "cur").contains(&String::from("1.host:2,Sa")));
    assert!(names(&dir.path().join("B"), "cur").is_empty());
    assert!(names(&dir.path().join("B"), "tmp").is_empty());
    let table = fs::read(dir.path().join("B/dovecot-keywords")).unwrap();
    assert_eq!(table, b"0 $Junk\n");

    client.entry_move("2.host", &source, &target, None).unwrap();
    assert_eq!(names(&root, "cur"), ["1.host:2,Sa"]);
    assert_eq!(names(&dir.path().join("B"), "cur").len(), 1);
}

#[test]
fn a_keyword_differing_by_case_takes_the_slot_the_file_names() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let (mut client, maildir) = store_with(root, b"0 $Forwarded\n");
    fs::write(root.join("cur/1.host:2,"), b"\r\n").unwrap();

    client
        .flags_add(&maildir, "1.host", &keyword("$forwarded"))
        .unwrap();
    assert_eq!(names(root, "cur"), ["1.host:2,a"]);

    client
        .flags_remove(&maildir, "1.host", &keyword("$FORWARDED"))
        .unwrap();
    assert_eq!(names(root, "cur"), ["1.host:2,"]);

    let table = fs::read_to_string(root.join("dovecot-keywords")).unwrap();
    assert_eq!(table, "0 $Forwarded\n");
}
