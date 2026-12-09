//! # Name guards
//!
//! Reserved names, traversals and line breaks are refused before any write.

#![cfg(all(feature = "client", feature = "std"))]

mod on_disk;

use std::{fs, path::Path};

use io_maildir::{
    client::MaildirRun,
    entry::MaildirUnique,
    entry::store::MaildirEntryStoreOutput,
    flag::{KeywordHeader, MaildirFlag, MaildirFlags},
    maildir::MaildirSubdir,
};
use tempfile::tempdir;

use crate::on_disk::OnDisk;

const RESERVED: [&str; 5] = ["cur", "new", "tmp", "Work/cur", "new/Kid"];

fn maildir_at(path: &Path) {
    for subdir in ["cur", "new", "tmp"] {
        fs::create_dir_all(path.join(subdir)).unwrap();
    }
}

fn disk(root: &Path) -> OnDisk {
    OnDisk::new(root.to_string_lossy().into_owned())
}

fn keywords(names: &[&str]) -> MaildirFlags {
    names.iter().copied().map(MaildirFlag::keyword).collect()
}

#[test]
fn creating_a_reserved_name_leaves_the_parent_maildir_alone() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("store");
    maildir_at(&root);
    maildir_at(&root.join("Work"));

    let mut disk = disk(&root);

    for name in RESERVED {
        assert!(
            disk.app.maildir_create(&disk.session, name).is_err(),
            "{name}"
        );
    }
    for name in [".", "..", "../Out", "Work/.."] {
        assert!(
            disk.app.maildir_create(&disk.session, name).is_err(),
            "{name}"
        );
    }

    assert_eq!(fs::read_dir(root.join("new")).unwrap().count(), 0);
    assert_eq!(fs::read_dir(root.join("cur")).unwrap().count(), 0);
    assert_eq!(fs::read_dir(root.join("Work/cur")).unwrap().count(), 0);
    assert!(!dir.path().join("Out").exists());
    assert!(!dir.path().join("cur").exists());
}

#[test]
fn deleting_or_renaming_a_reserved_name_keeps_the_messages() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("store");
    maildir_at(&root);
    maildir_at(&root.join("Work"));
    fs::write(root.join("new/1.host"), b"Subject: a\r\n\r\n").unwrap();
    fs::write(root.join("Work/cur/2.host:2,S"), b"Subject: b\r\n\r\n").unwrap();
    fs::create_dir_all(root.join("new/Kid")).unwrap();

    let mut disk = disk(&root);

    for name in RESERVED {
        assert!(
            disk.app.maildir_delete(&disk.session, name).is_err(),
            "{name}"
        );
        assert!(
            disk.app
                .maildir_rename(&disk.session, name, "Moved")
                .is_err(),
            "{name}"
        );
        assert!(
            disk.app
                .maildir_rename(&disk.session, "Work", name)
                .is_err(),
            "{name}"
        );
    }

    assert!(root.join("new/1.host").is_file());
    assert!(root.join("Work/cur/2.host:2,S").is_file());
    assert!(root.join("new/Kid").is_dir());
    assert!(!root.join("Moved").exists());
}

#[test]
fn loading_a_reserved_name_or_a_path_leaving_the_root_is_refused() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("store");
    maildir_at(dir.path());
    maildir_at(&root);
    maildir_at(&root.join("new"));
    maildir_at(&root.join("Work"));

    let mut disk = disk(&root);

    for name in ["new", "..", "Work/..", "."] {
        assert!(
            disk.app.maildir_load(&disk.session, name).is_err(),
            "{name}"
        );
    }

    disk.app.maildir_load(&disk.session, "").unwrap();
    disk.app.maildir_load(&disk.session, "Work").unwrap();
}

#[test]
fn maildirpp_takes_the_subdirectory_names_as_folder_names() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(root);

    let mut disk = disk(root);
    disk.session.store.maildirpp = true;

    disk.app.maildir_create(&disk.session, "new").unwrap();
    assert!(root.join(".new/cur").is_dir());
    disk.app.maildir_load(&disk.session, "new").unwrap();
    disk.app
        .maildir_rename(&disk.session, "new", "tmp")
        .unwrap();
    assert!(root.join(".tmp/cur").is_dir());
    disk.app.maildir_delete(&disk.session, "tmp").unwrap();
    assert!(!root.join(".tmp").exists());
    assert_eq!(fs::read_dir(root.join("new")).unwrap().count(), 0);
}

#[test]
fn a_keyword_holding_a_line_break_adds_no_slot_to_the_keyword_file() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(root);
    fs::write(root.join("dovecot-keywords"), "0 $Junk\n").unwrap();

    let mut disk = disk(root);
    disk.session.options.dovecot_keywords = true;
    let maildir = disk.app.maildir_load(&disk.session, "").unwrap();

    let flags = keywords(&["Work", "x\n0 $NotJunk"]);
    let MaildirEntryStoreOutput { id, .. } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &maildir,
            MaildirSubdir::Cur,
            &flags,
            b"\r\n".to_vec(),
            MaildirUnique::draw(),
        )
        .unwrap();
    let flags = keywords(&["y\r\n0 $NotJunk", " padded", ""]);
    disk.app
        .maildir_flags_add(&disk.session, &maildir, &id, &flags, MaildirUnique::draw())
        .unwrap();
    let flags = keywords(&["Work", "z\n0 $NotJunk"]);
    disk.app
        .maildir_flags_set(&disk.session, &maildir, &id, &flags, MaildirUnique::draw())
        .unwrap();

    let table = fs::read_to_string(root.join("dovecot-keywords")).unwrap();
    assert_eq!(table, "0 $Junk\n1 Work\n");

    let entry = disk
        .app
        .maildir_entry_get(&disk.session, &maildir, &id)
        .unwrap();
    let flags: Vec<&MaildirFlag> = entry.flags().iter().collect();
    assert_eq!(flags, [&MaildirFlag::keyword("Work")]);
}

#[test]
fn a_keyword_holding_a_line_break_adds_no_header_to_the_message() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(root);

    let mut disk = disk(root);
    disk.session.options.keywords_header = Some(KeywordHeader::XKeywords);
    let maildir = disk.app.maildir_load(&disk.session, "").unwrap();

    let flags = keywords(&["Work", "x\r\nBcc: eve@example.org", "y\r\n\r\nbody"]);
    let contents = b"Subject: a\r\n\r\nhello".to_vec();
    let MaildirEntryStoreOutput { path, .. } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &maildir,
            MaildirSubdir::Cur,
            &flags,
            contents,
            MaildirUnique::draw(),
        )
        .unwrap();

    let stored = fs::read_to_string(path.as_str()).unwrap();
    assert_eq!(stored, "X-Keywords: Work\r\nSubject: a\r\n\r\nhello");
}
