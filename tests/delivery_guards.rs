//! # Delivery guards
//!
//! A delivery never replaces an entry nor leaves a temporary file behind.

#![cfg(feature = "std")]

use std::{fs, path::Path, time::Duration};

use io_free::fs::FsError;
use io_maildir::{
    client::{MaildirClient, error::MaildirClientError, std::MaildirClientStd},
    coroutine::MaildirFsError,
    entry::{
        MaildirUnique, copy::MaildirEntryCopyError, r#move::MaildirEntryMoveError,
        store::MaildirEntryStoreError,
    },
    flag::{MaildirFlag, MaildirFlags},
    maildir::MaildirSubdir,
    options::MaildirOptions,
    store::MaildirStore,
};
use tempfile::tempdir;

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

/// A client drawing the same unique name inputs every time, as a caller
/// reusing them would.
struct Repeating(MaildirClientStd);

impl Repeating {
    fn new(root: &Path) -> Self {
        let root = root.to_string_lossy().into_owned();
        Self(MaildirClientStd::new(root))
    }
}

impl MaildirClient for Repeating {
    fn run<F, T, E>(&mut self, coroutine: F) -> Result<T, MaildirClientError>
    where
        F: Future<Output = Result<T, E>>,
        MaildirClientError: From<E>,
    {
        self.0.run(coroutine)
    }

    fn store(&self) -> &MaildirStore {
        &self.0.store
    }

    fn options(&self) -> &MaildirOptions {
        &self.0.options
    }

    fn unique(&mut self) -> MaildirUnique {
        MaildirUnique {
            time: Duration::new(1, 2),
            pid: 3,
            counter: 4,
            hostname: "host".into(),
        }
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

    let mut client = Repeating::new(root);
    let maildir = client.maildir_load("").unwrap();
    let flags = MaildirFlags::default();
    let subdir = MaildirSubdir::New;

    let first = client.entry_store(&maildir, subdir.clone(), &flags, b"first".to_vec());
    let first = first.unwrap();
    let second = client.entry_store(&maildir, subdir, &flags, b"second".to_vec());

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

    let mut client = Repeating::new(root);
    let a = client.maildir_load("A").unwrap();
    let b = client.maildir_load("B").unwrap();
    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
    let subdir = MaildirSubdir::Cur;
    let stored = client.entry_store(&b, subdir, &seen, b"target".to_vec());
    let stored = stored.unwrap();

    let copied = client.entry_copy("1.src", &a, &b, None);
    let err = clash(copied.unwrap_err());
    assert!(matches!(err.err, FsError::AlreadyExists), "{err:?}");
    assert_eq!(err.path, stored.path);

    let moved = client.entry_move("1.src", &a, &b, None);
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

    let mut client = MaildirClientStd::new(root.to_string_lossy().into_owned());
    client.options.dovecot_keywords = true;
    let a = client.maildir_load("A").unwrap();
    let b = client.maildir_load("B").unwrap();

    let copied = client.entry_copy("1.host", &a, &b, None);
    let moved = client.entry_move("1.host", &a, &b, None);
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

    let mut client = MaildirClientStd::new(root.to_string_lossy().into_owned());
    client.options.dovecot_keywords = true;
    let a = client.maildir_load("A").unwrap();
    let b = client.maildir_load("B").unwrap();

    fs::remove_dir(root.join("B/tmp")).unwrap();
    let flags = MaildirFlags::default();
    let subdir = MaildirSubdir::New;
    let stored = client
        .entry_store(&b, subdir, &flags, b"x".to_vec())
        .unwrap();
    assert_eq!(fs::read(stored.path.as_str()).unwrap(), b"x");

    fs::remove_dir(root.join("B/tmp")).unwrap();
    let copied = client.entry_copy("1.host", &a, &b, None).unwrap();
    assert!(root.join(format!("B/cur/{copied}:2,S")).is_file());

    fs::remove_dir(root.join("B/tmp")).unwrap();
    let mut work = MaildirFlags::default();
    work.extend_keywords(["Work"]);
    let subdir = MaildirSubdir::Cur;
    let stored = client
        .entry_store(&b, subdir, &work, b"y".to_vec())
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

    let mut client = Repeating::new(root);
    let a = client.maildir_load("A").unwrap();
    let b = client.maildir_load("B").unwrap();
    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
    let subdir = MaildirSubdir::Cur;

    let stored = client.entry_store(&b, subdir.clone(), &seen, b"target".to_vec());
    let err = clash(stored.unwrap_err());
    assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
    assert!(names(&root.join("B/tmp")).is_empty());

    let copied = client.entry_copy("1.src", &a, &b, None);
    let err = clash(copied.unwrap_err());
    assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
    assert!(names(&root.join("B/tmp")).is_empty());

    fs::set_permissions(&cur, fs::Permissions::from_mode(0o755)).unwrap();

    let stored = client.entry_store(&b, subdir, &seen, b"target".to_vec());
    assert_eq!(fs::read(stored.unwrap().path.as_str()).unwrap(), b"target");
    assert_eq!(fs::read(root.join("A/cur/1.src:2,S")).unwrap(), b"source");
}
