//! # Delivery guards
//!
//! A delivery never replaces an entry nor leaves a temporary file behind.

#![cfg(all(feature = "client", feature = "std"))]

mod on_disk;

use std::{fs, path::Path, time::Duration};

use io_free::fs::FsError;
use io_maildir::{
    client::{MaildirRun, error::MaildirClientError},
    coroutine::MaildirFsError,
    entry::{
        MaildirUnique, copy::MaildirEntryCopyError, r#move::MaildirEntryMoveError,
        store::MaildirEntryStoreError,
    },
    flag::{MaildirFlag, MaildirFlags},
    maildir::MaildirSubdir,
};
use tempfile::tempdir;

use crate::on_disk::OnDisk;

fn maildir_at(path: &Path) {
    for subdir in ["cur", "new", "tmp"] {
        fs::create_dir_all(path.join(subdir)).unwrap();
    }
}

fn names(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).unwrap();
    entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

/// The same unique name inputs every time, as a caller reusing them
/// would give.
fn repeated() -> MaildirUnique {
    MaildirUnique {
        time: Duration::new(1, 2),
        pid: 3,
        counter: 4,
        hostname: "host".into(),
    }
}

/// The filesystem error a refused delivery ends with.
fn clash(err: MaildirClientError) -> MaildirFsError {
    match err {
        MaildirClientError::EntryStore(MaildirEntryStoreError::Fs(err)) => err,
        MaildirClientError::EntryCopy(MaildirEntryCopyError::Fs(err)) => err,
        MaildirClientError::EntryMove(MaildirEntryMoveError::Fs(err)) => err,
        err => panic!("expected a filesystem error, got {err:?}"),
    }
}

#[test]
fn a_unique_given_twice_never_replaces_the_first_delivery() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(root);

    let mut disk = OnDisk::new(root.to_string_lossy().into_owned());
    let maildir = disk.app.maildir_load(&disk.session, "").unwrap();
    let flags = MaildirFlags::default();
    let subdir = MaildirSubdir::New;

    let first = disk.app.maildir_entry_store(
        &disk.session,
        &maildir,
        subdir.clone(),
        &flags,
        b"first".to_vec(),
        repeated(),
    );
    let first = first.unwrap();
    let second = disk.app.maildir_entry_store(
        &disk.session,
        &maildir,
        subdir,
        &flags,
        b"second".to_vec(),
        repeated(),
    );

    let err = clash(second.unwrap_err());
    assert!(matches!(err.err, FsError::AlreadyExists), "{err:?}");
    assert_eq!(err.path, first.path);
    assert_eq!(names(&root.join("new")), [first.id]);
    assert_eq!(fs::read(first.path.as_str()).unwrap(), b"first");
    assert!(names(&root.join("tmp")).is_empty());
}

#[test]
fn a_copy_or_a_move_onto_a_name_taken_fails_and_keeps_both() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(&root.join("A"));
    maildir_at(&root.join("B"));
    fs::write(root.join("A/cur/1.src:2,S"), b"source").unwrap();

    let mut disk = OnDisk::new(root.to_string_lossy().into_owned());
    let a = disk.app.maildir_load(&disk.session, "A").unwrap();
    let b = disk.app.maildir_load(&disk.session, "B").unwrap();
    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
    let subdir = MaildirSubdir::Cur;
    let stored = disk.app.maildir_entry_store(
        &disk.session,
        &b,
        subdir,
        &seen,
        b"target".to_vec(),
        repeated(),
    );
    let stored = stored.unwrap();

    let copied = disk
        .app
        .maildir_entry_copy(&disk.session, "1.src", &a, &b, None, repeated());
    let err = clash(copied.unwrap_err());
    assert!(matches!(err.err, FsError::AlreadyExists), "{err:?}");
    assert_eq!(err.path, stored.path);

    let moved = disk
        .app
        .maildir_entry_move(&disk.session, "1.src", &a, &b, None, repeated());
    let err = clash(moved.unwrap_err());
    assert!(matches!(err.err, FsError::AlreadyExists), "{err:?}");
    assert_eq!(err.path, stored.path);

    assert_eq!(fs::read(stored.path.as_str()).unwrap(), b"target");
    assert_eq!(fs::read(root.join("A/cur/1.src:2,S")).unwrap(), b"source");
    assert!(names(&root.join("B/tmp")).is_empty());
}

#[cfg(unix)]
#[test]
fn a_transfer_of_unnamed_letters_reads_no_target_keyword_file() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(&root.join("A"));
    maildir_at(&root.join("B"));
    fs::write(root.join("A/dovecot-keywords"), "0 Work\n").unwrap();
    fs::write(root.join("A/cur/1.host:2,Sz"), b"hello").unwrap();
    let target_file = root.join("B/dovecot-keywords");
    fs::write(&target_file, "0 Junk\n").unwrap();
    fs::set_permissions(&target_file, fs::Permissions::from_mode(0o000)).unwrap();

    let mut disk = OnDisk::new(root.to_string_lossy().into_owned());
    disk.session.options.dovecot_keywords = true;
    let a = disk.app.maildir_load(&disk.session, "A").unwrap();
    let b = disk.app.maildir_load(&disk.session, "B").unwrap();

    let copied =
        disk.app
            .maildir_entry_copy(&disk.session, "1.host", &a, &b, None, MaildirUnique::draw());
    let moved =
        disk.app
            .maildir_entry_move(&disk.session, "1.host", &a, &b, None, MaildirUnique::draw());
    fs::set_permissions(&target_file, fs::Permissions::from_mode(0o644)).unwrap();

    let copied = copied.unwrap();
    let moved = moved.unwrap();
    let mut cur = names(&root.join("B/cur"));
    cur.sort();
    let mut expected = [format!("{copied}:2,S"), format!("{moved}:2,S")];
    expected.sort();
    assert_eq!(cur, expected);
    assert_eq!(fs::read_to_string(&target_file).unwrap(), "0 Junk\n");
}

#[test]
fn a_tmp_pruned_after_load_is_made_again_by_a_delivery() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(&root.join("A"));
    maildir_at(&root.join("B"));
    fs::write(root.join("A/cur/1.host:2,S"), b"hello").unwrap();

    let mut disk = OnDisk::new(root.to_string_lossy().into_owned());
    disk.session.options.dovecot_keywords = true;
    let a = disk.app.maildir_load(&disk.session, "A").unwrap();
    let b = disk.app.maildir_load(&disk.session, "B").unwrap();

    fs::remove_dir(root.join("B/tmp")).unwrap();
    let flags = MaildirFlags::default();
    let subdir = MaildirSubdir::New;
    let stored = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &b,
            subdir,
            &flags,
            b"x".to_vec(),
            MaildirUnique::draw(),
        )
        .unwrap();
    assert_eq!(fs::read(stored.path.as_str()).unwrap(), b"x");

    fs::remove_dir(root.join("B/tmp")).unwrap();
    let copied = disk
        .app
        .maildir_entry_copy(&disk.session, "1.host", &a, &b, None, MaildirUnique::draw())
        .unwrap();
    assert!(root.join(format!("B/cur/{copied}:2,S")).is_file());

    fs::remove_dir(root.join("B/tmp")).unwrap();
    let mut work = MaildirFlags::default();
    work.extend_keywords(["Work"]);
    let subdir = MaildirSubdir::Cur;
    let stored = disk
        .app
        .maildir_entry_store(
            &disk.session,
            &b,
            subdir,
            &work,
            b"y".to_vec(),
            MaildirUnique::draw(),
        )
        .unwrap();
    let table = fs::read_to_string(root.join("B/dovecot-keywords")).unwrap();
    assert_eq!(table, "0 Work\n");
    assert!(stored.path.as_str().ends_with(":2,a"), "{}", stored.path);
    assert!(names(&root.join("B/tmp")).is_empty());
}

/// Skipped for root, who writes through any mode.
#[cfg(unix)]
#[test]
fn a_delivery_failing_at_its_rename_leaves_tmp_empty() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(&root.join("A"));
    maildir_at(&root.join("B"));
    fs::write(root.join("A/cur/1.src:2,S"), b"source").unwrap();
    let cur = root.join("B/cur");
    fs::set_permissions(&cur, fs::Permissions::from_mode(0o555)).unwrap();

    if fs::write(cur.join("probe"), b"").is_ok() {
        return;
    }

    let mut disk = OnDisk::new(root.to_string_lossy().into_owned());
    let a = disk.app.maildir_load(&disk.session, "A").unwrap();
    let b = disk.app.maildir_load(&disk.session, "B").unwrap();
    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
    let subdir = MaildirSubdir::Cur;

    let stored = disk.app.maildir_entry_store(
        &disk.session,
        &b,
        subdir.clone(),
        &seen,
        b"target".to_vec(),
        repeated(),
    );
    let err = clash(stored.unwrap_err());
    assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
    assert!(names(&root.join("B/tmp")).is_empty());

    let copied = disk
        .app
        .maildir_entry_copy(&disk.session, "1.src", &a, &b, None, repeated());
    let err = clash(copied.unwrap_err());
    assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
    assert!(names(&root.join("B/tmp")).is_empty());

    fs::set_permissions(&cur, fs::Permissions::from_mode(0o755)).unwrap();

    let stored = disk.app.maildir_entry_store(
        &disk.session,
        &b,
        subdir,
        &seen,
        b"target".to_vec(),
        repeated(),
    );
    assert_eq!(fs::read(stored.unwrap().path.as_str()).unwrap(), b"target");
    assert_eq!(fs::read(root.join("A/cur/1.src:2,S")).unwrap(), b"source");
}
