//! # Entry kinds
//!
//! Which directory entries a listing and a lookup take for messages.

#![cfg(all(feature = "client", feature = "std"))]

mod on_disk;

use std::{fs, path::Path};

use io_maildir::{client::MaildirRun, maildir::Maildir};
use tempfile::tempdir;

use crate::on_disk::OnDisk;

fn store_at(root: &Path) -> (OnDisk, Maildir) {
    for subdir in ["cur", "new", "tmp"] {
        fs::create_dir_all(root.join(subdir)).unwrap();
    }

    let mut disk = OnDisk::new(root.to_string_lossy().into_owned());
    let maildir = disk.app.maildir_load(&disk.session, "").unwrap();

    (disk, maildir)
}

fn listed(disk: &mut OnDisk, maildir: &Maildir) -> Vec<String> {
    let entries = disk.app.maildir_entry_list(maildir).unwrap();
    let names = entries.iter().map(|entry| entry.path().file_name());
    names.map(|name| name.unwrap().to_owned()).collect()
}

#[cfg(unix)]
#[test]
fn a_link_counts_as_what_it_points_to() {
    use std::os::unix::fs::symlink;

    let dir = tempdir().unwrap();
    let root = dir.path();
    let (mut disk, maildir) = store_at(root);
    fs::write(root.join("target"), b"\r\n").unwrap();
    symlink(root.join("target"), root.join("cur/1.host:2,S")).unwrap();
    symlink(root.join("tmp"), root.join("cur/2.host:2,S")).unwrap();
    symlink(root.join("nowhere"), root.join("cur/3.host:2,S")).unwrap();

    assert_eq!(listed(&mut disk, &maildir), ["1.host:2,S"]);
    assert!(disk.app.maildir_entry_locate(&maildir, "1.host").is_ok());
    assert!(disk.app.maildir_entry_locate(&maildir, "3.host").is_err());
}
