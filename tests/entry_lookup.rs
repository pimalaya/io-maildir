//! # Entry lookup
//!
//! An entry is found by its exact id, never by a prefix or a traversal.

#![cfg(feature = "std")]

use std::{fs, path::Path};

use io_maildir::{
    client::{MaildirClient, std::MaildirClientStd},
    entry::locate::MaildirEntryLocateOutput,
    flag::{MaildirFlag, MaildirFlags},
    maildir::{Maildir, MaildirSubdir},
    path::MaildirFsPath,
};
use tempfile::tempdir;

fn fixture() -> (tempfile::TempDir, MaildirClientStd, Maildir) {
    let dir = tempdir().expect("temporary maildir");
    for subdir in ["new", "cur", "tmp"] {
        fs::create_dir(dir.path().join(subdir)).expect("create subdirectory");
    }
    let root = MaildirFsPath::new(dir.path().to_string_lossy().into_owned());
    let maildir = Maildir::from_path(root.clone());
    (dir, MaildirClientStd::new(root), maildir)
}

fn put(maildir: &Maildir, subdir: &str, name: &str, bytes: &[u8]) {
    fs::write(
        maildir.path().as_str().to_owned() + "/" + subdir + "/" + name,
        bytes,
    )
    .expect("write fixture entry");
}

fn snapshot(maildir: &Maildir) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    for subdir in ["new", "cur", "tmp"] {
        for entry in fs::read_dir(maildir.path().as_str().to_owned() + "/" + subdir).unwrap() {
            let entry = entry.unwrap();
            if entry.path().is_file() {
                files.push((
                    entry.path().to_string_lossy().into_owned(),
                    fs::read(entry.path()).unwrap(),
                ));
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

#[test]
fn listed_plain_and_suffixed_entries_round_trip_without_mutation() {
    let (_dir, mut client, maildir) = fixture();
    let new_plain = b"Subject: plain\r\n\r\nnew plain";
    let new_suffixed = b"Subject: suffixed\r\n\r\nnew suffixed";
    let cur_plain = b"Subject: current\r\n\r\ncur plain";
    let cur_suffixed = b"Subject: flagged\r\n\r\ncur flagged";
    let sep = maildir.separator;
    put(&maildir, "new", "plain", new_plain);
    put(&maildir, "new", &format!("abc,U=5{sep}2,"), new_suffixed);
    put(&maildir, "cur", "cur-id", cur_plain);
    put(&maildir, "cur", &format!("cur-flag{sep}2,F"), cur_suffixed);
    let before = snapshot(&maildir);

    for (id, body, subdir, flagged) in [
        ("plain", new_plain.as_slice(), MaildirSubdir::New, false),
        (
            "abc,U=5",
            new_suffixed.as_slice(),
            MaildirSubdir::New,
            false,
        ),
        ("cur-id", cur_plain.as_slice(), MaildirSubdir::Cur, false),
        (
            "cur-flag",
            cur_suffixed.as_slice(),
            MaildirSubdir::Cur,
            true,
        ),
    ] {
        let listed = client.entry_list(&maildir).unwrap();
        let entry = listed.iter().find(|entry| entry.id() == Some(id)).unwrap();
        let got = client.entry_get(&maildir, id).unwrap();
        assert_eq!(got.contents(), body);
        assert_eq!(got.path(), entry.path());
        let MaildirEntryLocateOutput {
            path,
            subdir: actual_subdir,
            flags,
        } = client.entry_locate(&maildir, id).unwrap();
        assert_eq!(actual_subdir, subdir);
        assert_eq!(path, *entry.path());
        assert_eq!(flags.contains(&MaildirFlag::Flagged), flagged);
    }
    assert_eq!(
        snapshot(&maildir),
        before,
        "lookup and read must not mutate files"
    );
}

#[test]
fn overlapping_and_prefix_ids_resolve_only_exact_entries() {
    let (_dir, mut client, maildir) = fixture();
    put(&maildir, "cur", "abc:2,S", b"short");
    put(&maildir, "cur", "abc123:2,F", b"long");
    put(&maildir, "cur", "12345:2,S", b"numeric");
    assert_eq!(
        client.entry_get(&maildir, "abc").unwrap().contents(),
        b"short"
    );
    assert_eq!(
        client.entry_get(&maildir, "abc123").unwrap().contents(),
        b"long"
    );
    assert!(client.entry_get(&maildir, "missing").is_err());
    assert!(client.entry_get(&maildir, "1").is_err());
}

#[test]
fn delete_exact_id_leaves_prefix_neighbor_untouched() {
    let (_dir, mut client, maildir) = fixture();
    put(&maildir, "cur", "abc:2,S", b"requested");
    put(&maildir, "cur", "abc123:2,F", b"neighbor");
    client.entry_delete(&maildir, "abc").unwrap();
    assert!(!Path::new(&(maildir.path().as_str().to_owned() + "/cur/abc:2,S")).exists());
    assert_eq!(
        fs::read(maildir.path().as_str().to_owned() + "/cur/abc123:2,F").unwrap(),
        b"neighbor"
    );
}

#[test]
fn matching_directory_is_not_a_message_file() {
    let (_dir, mut client, maildir) = fixture();
    fs::create_dir(maildir.path().as_str().to_owned() + "/cur/folder").unwrap();
    assert!(client.entry_get(&maildir, "folder").is_err());
}

#[test]
fn full_basename_reads_and_flagged_new_entries_keep_their_identity() {
    let (_dir, mut client, maildir) = fixture();
    let sep = maildir.separator;
    put(
        &maildir,
        "cur",
        &format!("full-id{sep}2,F"),
        b"full basename",
    );
    put(&maildir, "new", &format!("new-id{sep}2,F"), b"flagged new");

    let full = format!("full-id{sep}2,F");
    let got = client.entry_get(&maildir, &full).unwrap();
    assert_eq!(got.contents(), b"full basename");
    let MaildirEntryLocateOutput {
        path,
        subdir,
        flags,
    } = client.entry_locate(&maildir, &full).unwrap();
    assert_eq!(path.file_name(), Some(full.as_str()));
    assert_eq!(subdir, MaildirSubdir::Cur);
    assert!(flags.contains(&MaildirFlag::Flagged));
    client
        .flags_add(
            &maildir,
            &full,
            &MaildirFlags::from_iter([MaildirFlag::Seen]),
        )
        .unwrap();
    let MaildirEntryLocateOutput {
        path: updated,
        flags: updated_flags,
        ..
    } = client.entry_locate(&maildir, "full-id").unwrap();
    assert!(updated_flags.contains(&MaildirFlag::Seen));
    assert!(updated_flags.contains(&MaildirFlag::Flagged));
    assert_eq!(
        updated.file_name(),
        Some(format!("full-id{sep}2,FS").as_str())
    );

    let listed = client.entry_list(&maildir).unwrap();
    let listed_new = listed
        .iter()
        .find(|entry| entry.id() == Some("new-id"))
        .unwrap();
    assert!(listed_new.flags().contains(&MaildirFlag::Flagged));
    let got_new = client.entry_get(&maildir, "new-id").unwrap();
    assert_eq!(got_new.contents(), b"flagged new");
    assert!(
        client
            .entry_locate(&maildir, "new-id")
            .unwrap()
            .flags
            .contains(&MaildirFlag::Flagged)
    );
}

#[test]
fn traversal_input_cannot_read_a_sibling_fixture() {
    let dir = tempdir().unwrap();
    let root_path = dir.path().join("maildir");
    for subdir in ["new", "cur", "tmp", "sibling/cur"] {
        fs::create_dir_all(root_path.join(subdir)).unwrap();
    }
    fs::write(root_path.join("sibling/cur/secret:2,S"), b"outside fixture").unwrap();
    let root = MaildirFsPath::new(root_path.to_string_lossy().into_owned());
    let maildir = Maildir::from_path(root.clone());
    let mut client = MaildirClientStd::new(root);
    assert!(
        client
            .entry_get(&maildir, "../sibling/cur/secret:2,S")
            .is_err()
    );
}

#[test]
fn prefix_failures_do_not_mutate_any_message_or_destination() {
    let (_dir, mut client, source) = fixture();
    let target_root = source.path().as_str().to_owned() + "/target";
    for subdir in ["new", "cur", "tmp"] {
        fs::create_dir_all(format!("{target_root}/{subdir}")).unwrap();
    }
    let target = Maildir::from_path(MaildirFsPath::new(target_root));
    put(&source, "cur", "abc123:2,F", b"the only message");
    let source_before = snapshot(&source);
    let target_before = snapshot(&target);
    let flags = MaildirFlags::from_iter([MaildirFlag::Seen]);

    let errors = [
        format!("{:?}", client.entry_get(&source, "abc").unwrap_err()),
        format!("{:?}", client.entry_delete(&source, "abc").unwrap_err()),
        format!(
            "{:?}",
            client
                .entry_move("abc", &source, &target, None)
                .unwrap_err()
        ),
        format!(
            "{:?}",
            client
                .entry_copy("abc", &source, &target, None)
                .unwrap_err()
        ),
        format!(
            "{:?}",
            client.flags_add(&source, "abc", &flags).unwrap_err()
        ),
        format!(
            "{:?}",
            client.flags_remove(&source, "abc", &flags).unwrap_err()
        ),
        format!(
            "{:?}",
            client.flags_set(&source, "abc", &flags).unwrap_err()
        ),
    ];
    for error in errors {
        assert!(
            error.contains("NotFound"),
            "expected locator NotFound, got {error}"
        );
    }
    assert_eq!(snapshot(&source), source_before);
    assert_eq!(snapshot(&target), target_before);
}

#[test]
fn exact_copy_and_move_find_flagged_new_entries() {
    let (_dir, mut client, source) = fixture();
    let target_root = source.path().as_str().to_owned() + "/target";
    for subdir in ["new", "cur", "tmp"] {
        fs::create_dir_all(format!("{target_root}/{subdir}")).unwrap();
    }
    let target = Maildir::from_path(MaildirFsPath::new(target_root));
    let sep = source.separator;
    let name = format!("chosen{sep}2,F");
    put(&source, "new", &name, b"selected source");

    client
        .entry_copy(&name, &source, &target, Some(MaildirSubdir::New))
        .unwrap();
    let copied = client.entry_list(&target).unwrap();
    assert_eq!(copied.len(), 1);
    assert_eq!(
        fs::read(copied.iter().next().unwrap().path().as_str()).unwrap(),
        b"selected source"
    );
    assert!(copied.iter().next().unwrap().flags().is_empty());
    assert!(Path::new(&(source.path().as_str().to_owned() + "/new/" + &name)).exists());

    client.entry_move("chosen", &source, &target, None).unwrap();
    let moved = client.entry_list(&target).unwrap();
    assert_eq!(moved.len(), 2);
    assert!(moved.iter().all(|entry| entry.flags().is_empty()));
    assert!(!Path::new(&(source.path().as_str().to_owned() + "/new/" + &name)).exists());

    let explicit_copy = format!("explicit-copy{sep}2,F");
    put(&source, "new", &explicit_copy, b"explicit copy");
    client
        .entry_copy("explicit-copy", &source, &target, Some(MaildirSubdir::Cur))
        .unwrap();

    let explicit_move = format!("explicit-move{sep}2,F");
    put(&source, "new", &explicit_move, b"explicit move");
    client
        .entry_move(&explicit_move, &source, &target, Some(MaildirSubdir::Cur))
        .unwrap();
    let final_entries = client.entry_list(&target).unwrap();
    assert_eq!(final_entries.len(), 4);
    let flagged = final_entries
        .iter()
        .filter(|entry| entry.flags().contains(&MaildirFlag::Flagged));
    assert!(
        flagged
            .clone()
            .all(|entry| entry.path().as_str().contains("/cur/"))
    );
    assert_eq!(flagged.count(), 2);
    assert!(Path::new(&(source.path().as_str().to_owned() + "/new/" + &explicit_copy)).exists());
    assert!(!Path::new(&(source.path().as_str().to_owned() + "/new/" + &explicit_move)).exists());
}
