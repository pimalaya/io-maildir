//! # Store guards
//!
//! The root, the links and the unreadable entries of a store on a real disk.

#![cfg(all(feature = "client", feature = "std"))]

mod on_disk;

use std::{error::Error, fs, path::Path};

use io_maildir::{
    client::MaildirRun,
    entry::MaildirUnique,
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

/// The messages of `err` and of every source under it, one level each.
fn chain(err: &dyn Error) -> String {
    let mut chain = err.to_string();
    let mut source = err.source();

    while let Some(err) = source {
        chain.push_str(": ");
        chain.push_str(&err.to_string());
        source = err.source();
    }

    chain
}

fn disk(root: &Path) -> OnDisk {
    OnDisk::new(root.to_string_lossy().into_owned())
}

fn names(disk: &mut OnDisk) -> Vec<String> {
    disk.app
        .maildir_list(&disk.session)
        .unwrap()
        .maildirs
        .iter()
        .map(|maildir| {
            let path = maildir.path().as_str();
            let root = disk.session.store.root.as_str();
            path.strip_prefix(root)
                .unwrap()
                .trim_start_matches('/')
                .to_owned()
        })
        .collect()
}

#[test]
fn deleting_or_renaming_the_root_leaves_the_store_whole() {
    for maildirpp in [false, true] {
        let dir = tempdir().unwrap();
        let root = dir.path().join("store");
        maildir_at(&root);
        maildir_at(&root.join("Work"));
        maildir_at(&root.join(".Sent"));
        fs::write(root.join("cur/1.host:2,S"), b"Subject: a\r\n\r\n").unwrap();

        let mut disk = disk(&root);
        disk.session.store.maildirpp = maildirpp;

        for name in ["", ".", "./", "Work/.."] {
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
        }

        assert!(root.join("cur/1.host:2,S").is_file());
        assert!(root.join("Work/cur").is_dir());
        assert!(root.join(".Sent/cur").is_dir());
        assert!(dir.path().join("store").is_dir());
    }
}

#[test]
fn a_copy_names_its_keywords_through_the_target_table() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(&root.join("A"));
    maildir_at(&root.join("B"));
    fs::write(
        root.join("A/dovecot-keywords"),
        "0 $Important\n1 $Junk\n2 Project X\n",
    )
    .unwrap();
    fs::write(root.join("B/dovecot-keywords"), "0 $Junk\n").unwrap();
    fs::write(root.join("A/cur/1.host:2,FSac"), b"Subject: a\r\n\r\n").unwrap();

    let mut disk = disk(root);
    disk.session.options.dovecot_keywords = true;
    let a = disk.app.maildir_load(&disk.session, "A").unwrap();
    let b = disk.app.maildir_load(&disk.session, "B").unwrap();

    let id = disk
        .app
        .maildir_entry_copy(&disk.session, "1.host", &a, &b, None, MaildirUnique::draw())
        .unwrap();
    let copy = disk.app.maildir_entry_get(&disk.session, &b, &id).unwrap();
    let mut flags: Vec<MaildirFlag> = copy.flags().iter().cloned().collect();
    flags.sort();
    let expected = [
        MaildirFlag::Flagged,
        MaildirFlag::Seen,
        MaildirFlag::keyword("$Important"),
        MaildirFlag::keyword("Project X"),
    ];
    assert_eq!(flags, expected);

    let id = disk
        .app
        .maildir_entry_move(&disk.session, "1.host", &a, &b, None, MaildirUnique::draw())
        .unwrap();
    let moved = disk.app.maildir_entry_get(&disk.session, &b, &id).unwrap();
    assert_eq!(moved.flags(), copy.flags());

    let table = fs::read_to_string(root.join("B/dovecot-keywords")).unwrap();
    assert!(table.contains("0 $Junk"), "{table}");
    assert!(
        table.contains("$Important") && table.contains("Project X"),
        "{table}"
    );
}

#[test]
fn a_copy_without_dovecot_keywords_keeps_the_letters() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(&root.join("A"));
    maildir_at(&root.join("B"));
    fs::write(root.join("A/cur/1.host:2,Sa"), b"Subject: a\r\n\r\n").unwrap();

    let mut disk = disk(root);
    let a = disk.app.maildir_load(&disk.session, "A").unwrap();
    let b = disk.app.maildir_load(&disk.session, "B").unwrap();

    let id = disk
        .app
        .maildir_entry_copy(
            &disk.session,
            "1.host",
            &a,
            &b,
            Some(MaildirSubdir::Cur),
            MaildirUnique::draw(),
        )
        .unwrap();
    assert!(root.join(format!("B/cur/{id}:2,Sa")).is_file());
}

#[cfg(unix)]
#[test]
fn a_symlink_back_to_an_ancestor_lists_nothing_twice() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("store");
    maildir_at(&root.join("Work"));
    std::os::unix::fs::symlink(&root, root.join("Loop")).unwrap();
    std::os::unix::fs::symlink(root.join("Work"), root.join("Work/Again")).unwrap();

    let mut disk = disk(&root);
    assert_eq!(names(&mut disk), ["Work"]);
    assert!(
        disk.app
            .maildir_list(&disk.session)
            .unwrap()
            .unreadable
            .is_empty()
    );
}

#[cfg(unix)]
#[test]
fn an_unreadable_entry_among_three_is_returned_with_its_error() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(&root.join("A"));
    for name in ["1.host:2,S", "2.host:2,S", "3.host:2,S"] {
        fs::write(root.join("A/cur").join(name), b"Subject: a\r\n\r\n").unwrap();
    }
    let locked = root.join("A/cur/2.host:2,S");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

    // NOTE: root (euid 0) reads through any mode, so the checks only
    // hold for an ordinary user.
    if fs::read(&locked).is_ok() {
        return;
    }

    let mut disk = disk(root);
    let a = disk.app.maildir_load(&disk.session, "A").unwrap();
    let entries: Vec<_> = disk
        .app
        .maildir_entry_list(&a)
        .unwrap()
        .into_iter()
        .collect();
    let read = disk
        .app
        .maildir_entry_read_readable(&disk.session, &a, &entries)
        .unwrap();
    let err = chain(
        &disk
            .app
            .maildir_entry_read_many(&disk.session, &a, &entries)
            .unwrap_err(),
    );

    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();

    let ids: Vec<_> = read.entries.iter().filter_map(|e| e.id()).collect();
    assert_eq!(ids, ["1.host", "3.host"]);
    assert_eq!(read.unreadable.len(), 1);

    let unreadable = &read.unreadable[0];
    let error = chain(&unreadable.error);
    assert_eq!(unreadable.entry.id(), Some("2.host"));
    assert!(error.contains("2.host:2,S"), "{error}");
    assert!(error.contains("ermission denied"), "{error}");
    assert!(err.contains("2.host:2,S"), "{err}");
}

#[cfg(unix)]
#[test]
fn a_folder_whose_mode_forbids_reading_is_returned_with_its_error() {
    use std::os::unix::fs::PermissionsExt;

    use io_free::fs::FsError;

    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(&root.join("A"));
    maildir_at(&root.join("Locked/Inner"));
    let locked = root.join("Locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

    // NOTE: root (euid 0) reads through any mode, so the checks only
    // hold for an ordinary user.
    if fs::read_dir(&locked).is_ok() {
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }

    let mut disk = disk(root);
    let listing = disk.app.maildir_list(&disk.session).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

    let maildirs: Vec<_> = listing
        .maildirs
        .iter()
        .map(|maildir| maildir.path().clone())
        .collect();
    assert_eq!(maildirs.len(), 1);
    assert!(maildirs[0].as_str().ends_with("/A"), "{maildirs:?}");
    assert_eq!(listing.unreadable.len(), 1);

    let unreadable = &listing.unreadable[0];
    let error = chain(&unreadable.error);
    assert!(unreadable.path.as_str().ends_with("/Locked"));
    assert!(matches!(unreadable.error.err, FsError::PermissionDenied));
    assert!(error.contains("Locked"), "{error}");
}

#[test]
fn a_flag_write_keeps_an_experimental_info_section() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(root);
    let name = "1.host:1,experimental";
    fs::write(root.join("cur").join(name), b"Subject: a\r\n\r\n").unwrap();

    let mut disk = disk(root);
    let maildir = disk.app.maildir_load(&disk.session, "").unwrap();
    let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);

    assert!(
        disk.app
            .maildir_flags_add(
                &disk.session,
                &maildir,
                "1.host",
                &seen,
                MaildirUnique::draw()
            )
            .is_err()
    );
    assert!(
        disk.app
            .maildir_entry_get(&disk.session, &maildir, "1.host")
            .unwrap()
            .flags()
            .is_empty()
    );
    assert!(root.join("cur").join(name).is_file());
}

#[test]
fn loading_an_unsearchable_folder_names_the_permission_error() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    let root = dir.path();
    let locked = root.join("Locked");
    maildir_at(&locked);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

    // NOTE: root searches through any mode, so the check only holds for
    // an ordinary user.
    if locked.join("cur").is_dir() {
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }

    let mut disk = disk(root);
    let err = chain(&disk.app.maildir_load(&disk.session, "Locked").unwrap_err());
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

    assert!(err.contains("Locked/cur"), "{err}");
    assert!(err.contains("ermission denied"), "{err}");
    assert!(!err.contains("missing"), "{err}");
}

#[test]
fn a_maildirpp_rename_or_delete_takes_the_children_along() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(root);
    maildir_at(&root.join(".Lists.rust"));
    maildir_at(&root.join(".Lists.rust.Kaffee"));
    maildir_at(&root.join(".Lists.rustacean"));
    maildir_at(&root.join(".Taken.Kaffee"));

    let mut disk = disk(root);
    disk.session.store.maildirpp = true;

    assert!(
        disk.app
            .maildir_rename(&disk.session, "Lists/rust", "Taken")
            .is_err()
    );
    assert!(root.join(".Lists.rust/cur").is_dir());

    disk.app
        .maildir_rename(&disk.session, "Lists/rust", "Lists/go")
        .unwrap();
    assert_eq!(
        names(&mut disk),
        [
            "",
            ".Lists.go",
            ".Lists.go.Kaffee",
            ".Lists.rustacean",
            ".Taken.Kaffee"
        ]
    );

    disk.app.maildir_delete(&disk.session, "Lists/go").unwrap();
    assert_eq!(names(&mut disk), ["", ".Lists.rustacean", ".Taken.Kaffee"]);
}
