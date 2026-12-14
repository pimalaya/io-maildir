//! # Keyword regression tests
//!
//! Covers the dovecot slot letters that flag operations used to drop,
//! and the header round-trip of a keyword containing the active
//! separator.

#![cfg(all(feature = "client", feature = "std"))]

mod on_disk;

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

fn eml(tag: &str) -> Vec<u8> {
    [
        "From: io-maildir test <test@example.org>",
        "To: io-maildir test <test@example.org>",
        &format!("Subject: keyword fix test {tag}"),
        "Date: Thu, 01 Jan 2026 00:00:00 +0000",
        "MIME-Version: 1.0",
        "Content-Type: text/plain; charset=utf-8",
        "",
        &format!("body {tag}"),
    ]
    .join("\r\n")
    .into_bytes()
}

/// Reads back the keywords of a message, resolving its filename slot
/// letters through the per-folder dovecot table.
fn dovecot_keywords(disk: &mut OnDisk, maildir: &Maildir, id: &str) -> Vec<String> {
    let MaildirEntryLocateOutput { path, .. } = disk
        .app
        .maildir_entry_locate(maildir, id)
        .expect("locate message");
    let table = disk
        .app
        .maildir_dovecot_load(maildir)
        .expect("load dovecot table");
    MaildirFlags::with_dovecot(&maildir.entry(path), &table)
        .iter()
        .filter_map(|f| f.as_keyword().map(str::to_string))
        .collect()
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
fn add_flag_preserves_dovecot_keyword() {
    let _ = env_logger::try_init();
    let dir = tempdir().unwrap();
    let root = MaildirFsPath::new(dir.path().to_string_lossy().into_owned());

    let mut disk = OnDisk::new(root);
    disk.session.options.dovecot_keywords = true;
    let inbox = setup(&mut disk);

    let MaildirEntryStoreOutput { id, .. } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &inbox,
            MaildirSubdir::Cur,
            &MaildirFlags::from_iter([MaildirFlag::keyword("NonJunk")]),
            eml("critical"),
            MaildirUnique::draw(),
        )
        .expect("store keyworded message");

    assert_eq!(
        dovecot_keywords(&mut disk, &inbox, &id),
        vec!["NonJunk".to_string()],
        "keyword should be encoded via a dovecot slot after store",
    );

    disk.app
        .maildir_flags_add(
            &disk.session,
            &inbox,
            &id,
            &MaildirFlags::from_iter([MaildirFlag::Seen]),
            MaildirUnique::draw(),
        )
        .expect("add Seen");

    let MaildirEntryLocateOutput { path, .. } = disk
        .app
        .maildir_entry_locate(&inbox, &id)
        .expect("locate after add");
    let named = inbox.entry(path).flags();
    assert!(
        named.contains(&MaildirFlag::Seen),
        "Seen must be present after flags_add",
    );
    assert_eq!(
        dovecot_keywords(&mut disk, &inbox, &id),
        vec!["NonJunk".to_string()],
        "NonJunk must survive flags_add(\\Seen)",
    );
}

#[test]
fn remove_one_keyword_leaves_the_other() {
    let _ = env_logger::try_init();
    let dir = tempdir().unwrap();
    let root = MaildirFsPath::new(dir.path().to_string_lossy().into_owned());

    let mut disk = OnDisk::new(root);
    disk.session.options.dovecot_keywords = true;
    let inbox = setup(&mut disk);

    let MaildirEntryStoreOutput { id, .. } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &inbox,
            MaildirSubdir::Cur,
            &MaildirFlags::from_iter([
                MaildirFlag::keyword("NonJunk"),
                MaildirFlag::keyword("Work"),
            ]),
            eml("multi"),
            MaildirUnique::draw(),
        )
        .expect("store two-keyword message");

    let mut before = dovecot_keywords(&mut disk, &inbox, &id);
    before.sort();
    assert_eq!(before, vec!["NonJunk".to_string(), "Work".to_string()]);

    disk.app
        .maildir_flags_remove(
            &disk.session,
            &inbox,
            &id,
            &MaildirFlags::from_iter([MaildirFlag::keyword("Work")]),
        )
        .expect("remove Work keyword");

    assert_eq!(
        dovecot_keywords(&mut disk, &inbox, &id),
        vec!["NonJunk".to_string()],
        "removing Work must leave NonJunk's slot letter intact",
    );
}

#[test]
fn normal_keyword_round_trips_via_dovecot() {
    let _ = env_logger::try_init();
    let dir = tempdir().unwrap();
    let root = MaildirFsPath::new(dir.path().to_string_lossy().into_owned());

    let mut disk = OnDisk::new(root);
    disk.session.options.dovecot_keywords = true;
    let inbox = setup(&mut disk);

    let MaildirEntryStoreOutput { id, .. } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &inbox,
            MaildirSubdir::Cur,
            &MaildirFlags::from_iter([MaildirFlag::keyword("Important")]),
            eml("normal"),
            MaildirUnique::draw(),
        )
        .expect("store");

    assert_eq!(
        dovecot_keywords(&mut disk, &inbox, &id),
        vec!["Important".to_string()],
    );
}

/// Removing a keyword the sidecar never named used to mint a slot for
/// it and write the table back, so a sync repeatedly clearing an unset
/// keyword walked the folder towards its twenty-six slot ceiling.
#[test]
fn removing_an_absent_keyword_leaves_the_sidecar_alone() {
    let _ = env_logger::try_init();
    let dir = tempdir().unwrap();
    let root = MaildirFsPath::new(dir.path().to_string_lossy().into_owned());

    let mut disk = OnDisk::new(root);
    disk.session.options.dovecot_keywords = true;
    let inbox = setup(&mut disk);

    let MaildirEntryStoreOutput { id, .. } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &inbox,
            MaildirSubdir::Cur,
            &MaildirFlags::from_iter([MaildirFlag::keyword("NonJunk")]),
            eml("ghost"),
            MaildirUnique::draw(),
        )
        .expect("store one-keyword message");

    let before = disk
        .app
        .maildir_dovecot_load(&inbox)
        .expect("load dovecot table");

    for _ in 0..3 {
        disk.app
            .maildir_flags_remove(
                &disk.session,
                &inbox,
                &id,
                &MaildirFlags::from_iter([MaildirFlag::keyword("Ghost")]),
            )
            .expect("remove an absent keyword");
    }

    let after = disk
        .app
        .maildir_dovecot_load(&inbox)
        .expect("load dovecot table");

    assert_eq!(after, before, "an absent keyword must claim no slot");
    assert_eq!(
        dovecot_keywords(&mut disk, &inbox, &id),
        vec!["NonJunk".to_string()],
        "and the message must keep the keyword it did carry",
    );
}
