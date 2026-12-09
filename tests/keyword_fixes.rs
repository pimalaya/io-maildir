//! # Keyword regression tests
//!
//! Covers the dovecot slot letters that flag operations used to drop,
//! and the header round-trip of a keyword containing the active
//! separator.

#![cfg(all(feature = "client", feature = "std"))]

mod on_disk;

use std::{collections::BTreeMap, path::Path};

use io_maildir::{
    client::MaildirRun,
    entry::MaildirUnique,
    entry::{MaildirEntry, headers::extract_keywords_header},
    entry::{locate::MaildirEntryLocateOutput, store::MaildirEntryStoreOutput},
    flag::{KeywordHeader, MaildirFlag, MaildirFlags},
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

#[test]
fn normal_keyword_round_trips_via_header() {
    let _ = env_logger::try_init();
    let dir = tempdir().unwrap();
    let root = MaildirFsPath::new(dir.path().to_string_lossy().into_owned());

    let mut disk = OnDisk::new(root);
    disk.session.options.keywords_header = Some(KeywordHeader::XKeywords);
    let inbox = setup(&mut disk);

    let MaildirEntryStoreOutput { id, .. } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &inbox,
            MaildirSubdir::Cur,
            &MaildirFlags::from_iter([MaildirFlag::keyword("Important")]),
            eml("hdr"),
            MaildirUnique::draw(),
        )
        .expect("store");

    let MaildirEntryLocateOutput { path, .. } =
        disk.app.maildir_entry_locate(&inbox, &id).expect("locate");
    let entry = MaildirEntry::from_path(path);
    let msg = disk
        .app
        .maildir_entry_read(&disk.session, &inbox, &entry)
        .expect("read");
    let kws = extract_keywords_header(msg.contents(), KeywordHeader::XKeywords);
    assert_eq!(kws, vec!["Important".to_string()]);
}

#[test]
fn keyword_with_separator_is_dropped_not_corrupted() {
    let _ = env_logger::try_init();
    let dir = tempdir().unwrap();
    let root = MaildirFsPath::new(dir.path().to_string_lossy().into_owned());

    let mut disk = OnDisk::new(root);
    disk.session.options.keywords_header = Some(KeywordHeader::XKeywords);
    let inbox = setup(&mut disk);

    let MaildirEntryStoreOutput { id, .. } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &inbox,
            MaildirSubdir::Cur,
            &MaildirFlags::from_iter([MaildirFlag::keyword("Foo,Bar")]),
            eml("sep"),
            MaildirUnique::draw(),
        )
        .expect("store");

    let MaildirEntryLocateOutput { path, .. } =
        disk.app.maildir_entry_locate(&inbox, &id).expect("locate");
    let entry = MaildirEntry::from_path(path);
    let msg = disk
        .app
        .maildir_entry_read(&disk.session, &inbox, &entry)
        .expect("read");
    let kws = extract_keywords_header(msg.contents(), KeywordHeader::XKeywords);

    assert!(
        !kws.iter().any(|k| k == "Foo"),
        "no corrupted `Foo` fragment should appear",
    );
    assert!(
        !kws.iter().any(|k| k == "Bar"),
        "no corrupted `Bar` fragment should appear",
    );
    assert!(
        kws.is_empty(),
        "the corruptible keyword should be dropped entirely, got {kws:?}",
    );

    let MaildirEntryLocateOutput {
        path: final_path, ..
    } = disk
        .app
        .maildir_entry_locate(&inbox, &id)
        .expect("still located");
    assert!(Path::new(final_path.as_str()).is_file());
}

/// A dovecot `,S=<size>,W=<vsize>` extension lives in the unique part,
/// before the info section, so it is never a flag.
#[test]
fn size_extensions_are_not_flags() {
    let no_info = MaildirEntry::from_path("/x/new/1614632942.M123P456.host,S=1234,W=1256");
    let flags = MaildirFlags::from(&no_info);
    assert!(
        flags.is_empty(),
        "an entry with no info section has no flags, got {:?}",
        flags.to_string(),
    );

    let no_comma = MaildirEntry::from_path("/x/new/1614632942.M123P456.host");
    assert!(MaildirFlags::from(&no_comma).is_empty());

    let with_info = MaildirEntry::from_path("/x/cur/1614632942.M123P456.host,S=1234,W=1256:2,Sa");
    let flags = MaildirFlags::from(&with_info);
    assert!(flags.contains(&MaildirFlag::Seen), "Seen must parse");
    assert_eq!(
        flags.to_string(),
        "Sa",
        "the dovecot slot letter must survive beside the named flag",
    );
}

/// Same rule for the dovecot-resolving reader, or a lowercase letter of
/// the unique part could resolve into a keyword the message never had.
#[test]
fn size_extensions_do_not_resolve_as_dovecot_keywords() {
    let table = BTreeMap::from([('a', "NonJunk".to_string()), ('w', "Work".to_string())]);

    let no_info = MaildirEntry::from_path("/x/new/1614632942.M123P456.host,a");
    let resolved = MaildirFlags::with_dovecot(&no_info, &table);
    assert!(
        resolved.is_empty(),
        "no info section means no keywords, got {resolved:?}",
    );

    let with_info = MaildirEntry::from_path("/x/cur/1614632942.M123P456.host:2,Sa");
    let resolved: Vec<String> = MaildirFlags::with_dovecot(&with_info, &table)
        .iter()
        .filter_map(|f| f.as_keyword().map(str::to_string))
        .collect();
    assert_eq!(resolved, vec!["NonJunk".to_string()]);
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
