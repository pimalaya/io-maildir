//! # End-to-end Maildir test flow
//!
//! Runs the `MaildirRun` commands on a catalogue over io-fs-std's
//! filesystem module, against a freshly created tempdir. The test is
//! autonomous: it provisions its own Maildirs and its own messages, then
//! exercises every public operation in sequence:
//!
//! ```text
//! NEW CATALOGUE
//!   → MAILDIR LIST              (baseline: empty)
//!   → MAILDIR CREATE inbox / drafts
//!   → MAILDIR LIST              (verify both visible)
//!   → MESSAGE STORE x3          (/new, /cur, /cur with Seen)
//!   → LIST ENTRIES              (verify count + ids, no body read)
//!   → READ ENTRY                (single, body round-trip)
//!   → READ ENTRIES              (sequential bulk)
//!   → GET                       (full message by id)
//!   → LOCATE                    (path + subdir + flags by id)
//!   → FLAGS SET on /new         (no-op: verify path/subdir/flags unchanged)
//!   → FLAGS SET Seen on /cur    (renames file in place)
//!   → FLAGS ADD Flagged         (verify Seen + Flagged both present)
//!   → FLAGS REMOVE Seen         (verify only Flagged remains)
//!   → COPY inbox→drafts         (fresh id minted, body + flags preserved)
//!   → MOVE inbox→drafts         (entry_c, fresh id, inbox shrinks)
//!   → RENAME drafts → archive   (verify old gone, new exists)
//!   → DELETE MAILDIR archive    (verify dir gone)
//!   → MAILDIR LIST              (final state: only inbox)
//! ```

#![cfg(all(feature = "client", feature = "std"))]

mod on_disk;

use std::{fs, path::Path};

use io_maildir::{
    client::MaildirRun,
    entry::MaildirUnique,
    entry::{locate::MaildirEntryLocateOutput, store::MaildirEntryStoreOutput},
    flag::{MaildirFlag, MaildirFlags},
    maildir::MaildirSubdir,
    path::MaildirFsPath,
};
use tempfile::tempdir;

use crate::on_disk::OnDisk;

#[test]
fn end_to_end() {
    let _ = env_logger::try_init();

    let dir = tempdir().expect("create tempdir");
    let root = MaildirFsPath::new(dir.path().to_string_lossy().into_owned());
    let mut disk = OnDisk::new(root.clone());

    // ── MAILDIR LIST (baseline) ─────────────────────────────────────

    let maildirs = disk
        .app
        .maildir_list(&disk.session)
        .expect("list maildirs (baseline)")
        .maildirs;
    assert!(maildirs.is_empty(), "root should be empty initially");

    // ── MAILDIR CREATE ──────────────────────────────────────────────

    disk.app
        .maildir_create(&disk.session, "inbox")
        .expect("create inbox");
    disk.app
        .maildir_create(&disk.session, "drafts")
        .expect("create drafts");

    let inbox = disk
        .app
        .maildir_load(&disk.session, "inbox")
        .expect("load inbox");
    let drafts = disk
        .app
        .maildir_load(&disk.session, "drafts")
        .expect("load drafts");

    for maildir in [&inbox, &drafts] {
        assert!(Path::new(maildir.cur().as_str()).is_dir());
        assert!(Path::new(maildir.new().as_str()).is_dir());
        assert!(Path::new(maildir.tmp().as_str()).is_dir());
    }

    // ── MAILDIR LIST (after create) ─────────────────────────────────

    let maildirs = disk
        .app
        .maildir_list(&disk.session)
        .expect("list maildirs")
        .maildirs;
    assert_eq!(maildirs.len(), 2);
    assert!(maildirs.contains(&inbox));
    assert!(maildirs.contains(&drafts));

    // ── MESSAGE STORE x3 ────────────────────────────────────────────

    let body_a = build_eml("alice@example.org", "first");
    let body_b = build_eml("bob@example.org", "second");
    let body_c = build_eml("carol@example.org", "third");

    let MaildirEntryStoreOutput {
        id: id_a,
        path: path_a,
    } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &inbox,
            MaildirSubdir::New,
            &MaildirFlags::default(),
            body_a.clone().into_bytes(),
            MaildirUnique::draw(),
        )
        .expect("store first message");
    let MaildirEntryStoreOutput {
        id: id_b,
        path: path_b,
    } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &inbox,
            MaildirSubdir::Cur,
            &MaildirFlags::default(),
            body_b.clone().into_bytes(),
            MaildirUnique::draw(),
        )
        .expect("store second message");
    let MaildirEntryStoreOutput {
        id: id_c,
        path: path_c,
    } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &inbox,
            MaildirSubdir::Cur,
            &MaildirFlags::from_iter([MaildirFlag::Seen]),
            body_c.clone().into_bytes(),
            MaildirUnique::draw(),
        )
        .expect("store third message");

    for path in [&path_a, &path_b, &path_c] {
        assert!(Path::new(path.as_str()).is_file());
    }
    assert!(path_a.starts_with(&inbox.new()), "id_a should live in /new");
    assert!(path_b.starts_with(&inbox.cur()), "id_b should live in /cur");
    assert!(
        path_c.starts_with(&inbox.cur()),
        "id_c should live in /cur with flags",
    );
    assert_ne!(id_a, id_b);
    assert_ne!(id_b, id_c);
    assert_ne!(id_a, id_c);

    // ── LIST ENTRIES (no body read) ─────────────────────────────────

    let entries = disk.app.maildir_entry_list(&inbox).expect("list entries");
    assert_eq!(entries.len(), 3, "expected three entries after store");

    let listed_ids: Vec<&str> = entries.iter().filter_map(|e| e.id()).collect();
    for id in [&id_a, &id_b, &id_c] {
        assert!(
            listed_ids.contains(&id.as_str()),
            "id {id} missing from listing",
        );
    }

    // Flags decoded from filename round-trip via MaildirEntry::flags
    let entry_c = entries
        .iter()
        .find(|e| e.id() == Some(id_c.as_str()))
        .expect("locate entry_c");
    assert!(
        entry_c.flags().contains(&MaildirFlag::Seen),
        "entry_c should carry the Seen flag in its filename",
    );

    // ── READ ENTRY (single round-trip) ──────────────────────────────

    let entry_a = entries
        .iter()
        .find(|e| e.id() == Some(id_a.as_str()))
        .expect("locate entry_a");
    let msg_a = disk
        .app
        .maildir_entry_read(&disk.session, &inbox, entry_a)
        .expect("read entry_a");
    assert_eq!(msg_a.id(), Some(id_a.as_str()));
    assert_eq!(msg_a.contents(), body_a.as_bytes());

    // ── READ ENTRIES (sequential bulk) ──────────────────────────────

    let entries_vec: Vec<_> = entries.iter().cloned().collect();
    let bulk_seq = disk
        .app
        .maildir_entry_read_many(&disk.session, &inbox, &entries_vec)
        .expect("read entries (sequential)");
    assert_eq!(bulk_seq.len(), 3);
    let seq_ids: Vec<&str> = bulk_seq.iter().filter_map(|m| m.id()).collect();
    for id in [&id_a, &id_b, &id_c] {
        assert!(seq_ids.contains(&id.as_str()));
    }

    // ── GET (full message by id) ────────────────────────────────────

    let fetched = disk
        .app
        .maildir_entry_get(&disk.session, &inbox, &id_b)
        .expect("get entry_b");
    assert_eq!(fetched.id(), Some(id_b.as_str()));
    assert_eq!(fetched.contents(), body_b.as_bytes());

    // ── LOCATE (path + subdir + flags) ──────────────────────────────

    let MaildirEntryLocateOutput {
        path: located_path,
        subdir: located_subdir,
        flags: located_flags,
    } = disk
        .app
        .maildir_entry_locate(&inbox, &id_a)
        .expect("locate entry_a");
    assert_eq!(located_path, path_a);
    assert_eq!(located_subdir, MaildirSubdir::New);
    assert!(located_flags.is_empty(), "entry_a stored without flags");

    // ── FLAGS SET (moves a /new entry into /cur) ────────────────────

    // Per the Maildir spec, only /cur carries flags, so an entry in
    // /new gaining one moves there under the same id.
    disk.app
        .maildir_flags_set(
            &disk.session,
            &inbox,
            &id_a,
            &MaildirFlags::from_iter([MaildirFlag::Seen]),
            MaildirUnique::draw(),
        )
        .expect("set flags on /new entry_a");
    let MaildirEntryLocateOutput {
        path: moved_path,
        subdir: moved_subdir,
        flags: moved_flags,
    } = disk
        .app
        .maildir_entry_locate(&inbox, &id_a)
        .expect("locate entry_a after set");
    assert_eq!(moved_subdir, MaildirSubdir::Cur);
    assert_eq!(moved_path, inbox.cur().join(&format!("{id_a}:2,S")));
    assert!(moved_flags.contains(&MaildirFlag::Seen));
    assert!(
        !Path::new(path_a.as_str()).exists(),
        "old /new path should no longer exist",
    );

    // ── FLAGS SET (renames /cur file) ───────────────────────────────

    disk.app
        .maildir_flags_set(
            &disk.session,
            &inbox,
            &id_b,
            &MaildirFlags::from_iter([MaildirFlag::Seen]),
            MaildirUnique::draw(),
        )
        .expect("set flags Seen on entry_b");

    let MaildirEntryLocateOutput {
        path: after_set_path,
        subdir: after_set_subdir,
        flags: after_set_flags,
    } = disk
        .app
        .maildir_entry_locate(&inbox, &id_b)
        .expect("locate entry_b after set");
    assert_eq!(after_set_subdir, MaildirSubdir::Cur);
    assert!(after_set_flags.contains(&MaildirFlag::Seen));
    assert!(
        !Path::new(path_b.as_str()).exists(),
        "old flag-less /cur path should no longer exist",
    );
    assert!(Path::new(after_set_path.as_str()).is_file());

    // ── FLAGS ADD (union with existing) ─────────────────────────────

    disk.app
        .maildir_flags_add(
            &disk.session,
            &inbox,
            &id_b,
            &MaildirFlags::from_iter([MaildirFlag::Flagged]),
            MaildirUnique::draw(),
        )
        .expect("add Flagged on entry_b");

    let MaildirEntryLocateOutput {
        flags: after_add_flags,
        ..
    } = disk
        .app
        .maildir_entry_locate(&inbox, &id_b)
        .expect("locate entry_b after add");
    assert!(after_add_flags.contains(&MaildirFlag::Seen));
    assert!(after_add_flags.contains(&MaildirFlag::Flagged));

    // ── FLAGS REMOVE (subtraction) ──────────────────────────────────

    disk.app
        .maildir_flags_remove(
            &disk.session,
            &inbox,
            &id_b,
            &MaildirFlags::from_iter([MaildirFlag::Seen]),
        )
        .expect("remove Seen on entry_b");

    let MaildirEntryLocateOutput {
        flags: after_remove_flags,
        ..
    } = disk
        .app
        .maildir_entry_locate(&inbox, &id_b)
        .expect("locate entry_b after remove");
    assert!(!after_remove_flags.contains(&MaildirFlag::Seen));
    assert!(after_remove_flags.contains(&MaildirFlag::Flagged));

    // ── COPY (inbox → drafts) ───────────────────────────────────────

    // A copy is a fresh delivery into the target: it mints a brand-new
    // unique name (never reuses the source basename) and preserves flags.
    let copy_id = disk
        .app
        .maildir_entry_copy(
            &disk.session,
            &id_b,
            &inbox,
            &drafts,
            Some(MaildirSubdir::Cur),
            MaildirUnique::draw(),
        )
        .expect("copy entry_b to drafts");
    assert_ne!(copy_id, id_b);
    disk.app
        .maildir_entry_locate(&drafts, &copy_id)
        .expect("the copy is found by the id it got");

    assert_eq!(
        disk.app.maildir_entry_list(&inbox).unwrap().len(),
        3,
        "inbox still holds 3 entries after copy",
    );
    let drafts_after_copy = disk.app.maildir_entry_list(&drafts).unwrap();
    assert_eq!(
        drafts_after_copy.len(),
        1,
        "drafts now holds 1 entry from the copy",
    );
    let copy_b = drafts_after_copy.iter().next().expect("one drafts entry");
    assert_ne!(
        copy_b.id(),
        Some(id_b.as_str()),
        "copy must mint a fresh id, not reuse the source basename",
    );
    assert_eq!(
        disk.app
            .maildir_entry_read(&disk.session, &drafts, copy_b)
            .expect("read copied entry")
            .contents(),
        body_b.as_bytes(),
        "copy must carry the source body",
    );
    // entry_b carries only Flagged at this point (Seen was removed above).
    assert!(
        copy_b.flags().contains(&MaildirFlag::Flagged),
        "copy must preserve the source flags",
    );
    assert_eq!(
        fs::read_dir(drafts.tmp().as_str())
            .expect("read drafts tmp")
            .count(),
        0,
        "copy must leave no file behind in the target tmp",
    );

    // ── MOVE (inbox → drafts, entry_c) ──────────────────────────────

    // A move relocates the entry under a fresh unique name as well.
    disk.app
        .maildir_entry_move(
            &disk.session,
            &id_c,
            &inbox,
            &drafts,
            Some(MaildirSubdir::Cur),
            MaildirUnique::draw(),
        )
        .expect("move entry_c to drafts");

    assert_eq!(
        disk.app.maildir_entry_list(&inbox).unwrap().len(),
        2,
        "inbox should hold 2 entries after move",
    );
    let drafts_after_move = disk.app.maildir_entry_list(&drafts).unwrap();
    assert_eq!(
        drafts_after_move.len(),
        2,
        "drafts should hold 2 entries after move",
    );
    assert!(
        drafts_after_move
            .iter()
            .all(|e| e.id() != Some(id_c.as_str())),
        "move must mint a fresh id, not reuse the source basename",
    );

    // ── RENAME (drafts → archive) ───────────────────────────────────

    disk.app
        .maildir_rename(&disk.session, "drafts", "archive")
        .expect("rename drafts → archive");
    assert!(
        !Path::new(root.join("drafts").as_str()).exists(),
        "old drafts path should be gone",
    );
    assert!(
        Path::new(root.join("archive").as_str()).is_dir(),
        "new archive path should exist",
    );

    let archive = disk
        .app
        .maildir_load(&disk.session, "archive")
        .expect("load archive after rename");

    // The copy of body_b lives in archive under a fresh id; find it by
    // content (not by id_b, which the copy no longer carries) and delete it.
    let archive_entries = disk
        .app
        .maildir_entry_list(&archive)
        .expect("list archive entries");
    let archived_b = archive_entries
        .iter()
        .find(|e| {
            disk.app
                .maildir_entry_read(&disk.session, &archive, e)
                .map(|m| m.contents() == body_b.as_bytes())
                .unwrap_or(false)
        })
        .expect("locate copy of body_b in archive");
    fs::remove_file(archived_b.path().as_str()).expect("remove archived copy of body_b");
    assert_eq!(
        disk.app.maildir_entry_list(&archive).unwrap().len(),
        1,
        "archive should hold 1 entry after manual file removal",
    );

    // ── DELETE MAILDIR ──────────────────────────────────────────────

    disk.app
        .maildir_delete(&disk.session, "archive")
        .expect("delete archive");
    assert!(
        !Path::new(archive.path().as_str()).exists(),
        "archive dir should be removed",
    );

    let maildirs = disk
        .app
        .maildir_list(&disk.session)
        .expect("list after delete")
        .maildirs;
    assert_eq!(maildirs.len(), 1, "only inbox should remain");
    assert!(maildirs.contains(&inbox));
}

fn build_eml(from: &str, tag: &str) -> String {
    [
        &format!("From: io-maildir test <{from}>"),
        &format!("To: io-maildir test <{from}>"),
        &format!("Subject: io-maildir integration test {tag}"),
        "Date: Thu, 01 Jan 2026 00:00:00 +0000",
        "MIME-Version: 1.0",
        "Content-Type: text/plain; charset=utf-8",
        "",
        &format!("This is automated test email {tag} from io-maildir tests."),
    ]
    .join("\r\n")
}

/// The Maildir++ layout on a real store: the root is the inbox and every
/// folder a dotted sibling of its cur/new/tmp, renamed and deleted with
/// its children.
#[test]
fn a_maildirpp_store_runs_every_command() {
    let _ = env_logger::try_init();

    let dir = tempdir().expect("create tempdir");
    let root = MaildirFsPath::new(dir.path().to_string_lossy().into_owned());
    let mut disk = OnDisk::new(root.clone());
    disk.session.store.maildirpp = true;

    for name in ["", "Lists", "Lists/rust"] {
        disk.app
            .maildir_create(&disk.session, name)
            .expect("create maildir");
    }
    for path in ["cur", ".Lists/cur", ".Lists.rust/new", ".Lists.rust/tmp"] {
        assert!(Path::new(root.join(path).as_str()).is_dir(), "{path}");
    }
    assert!(!Path::new(root.join("Lists").as_str()).exists());

    let maildirs = disk
        .app
        .maildir_list(&disk.session)
        .expect("list maildirs")
        .maildirs;
    assert_eq!(maildirs.len(), 3);

    let inbox = disk
        .app
        .maildir_load(&disk.session, "")
        .expect("load inbox");
    let rust = disk
        .app
        .maildir_load(&disk.session, "Lists/rust")
        .expect("load Lists/rust");
    assert_eq!(rust.path(), &root.join(".Lists.rust"));

    let body = build_eml("dave@example.org", "maildir++");
    let MaildirEntryStoreOutput { id, .. } = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &rust,
            MaildirSubdir::Cur,
            &MaildirFlags::from_iter([MaildirFlag::Seen]),
            body.clone().into_bytes(),
            MaildirUnique::draw(),
        )
        .expect("store into Lists/rust");

    let copy_id = disk
        .app
        .maildir_entry_copy(
            &disk.session,
            &id,
            &rust,
            &inbox,
            None,
            MaildirUnique::draw(),
        )
        .expect("copy into the inbox");
    let copy = disk
        .app
        .maildir_entry_get(&disk.session, &inbox, &copy_id)
        .expect("get the copy");
    assert_eq!(copy.contents(), body.as_bytes());

    disk.app
        .maildir_rename(&disk.session, "Lists", "Archive")
        .expect("rename Lists to Archive");
    assert!(!Path::new(root.join(".Lists").as_str()).exists());
    assert!(!Path::new(root.join(".Lists.rust").as_str()).exists());

    let archived = disk
        .app
        .maildir_load(&disk.session, "Archive/rust")
        .expect("load Archive/rust");
    assert_eq!(archived.path(), &root.join(".Archive.rust"));
    let moved = disk
        .app
        .maildir_entry_get(&disk.session, &archived, &id)
        .expect("the entry follows its folder");
    assert_eq!(moved.contents(), body.as_bytes());

    disk.app
        .maildir_delete(&disk.session, "Archive")
        .expect("delete Archive");
    assert!(!Path::new(root.join(".Archive").as_str()).exists());
    assert!(!Path::new(root.join(".Archive.rust").as_str()).exists());

    let maildirs = disk
        .app
        .maildir_list(&disk.session)
        .expect("list after delete")
        .maildirs;
    assert_eq!(maildirs.len(), 1, "only the inbox should remain");
    assert!(maildirs.contains(&inbox));
}
