//! # Listing sidecars
//!
//! A store listing skips the plain files beside its folders.

#![cfg(all(feature = "client", feature = "std"))]

mod on_disk;

use std::fs;

use io_maildir::client::MaildirRun;
use tempfile::tempdir;

use crate::on_disk::OnDisk;

#[test]
fn a_store_holding_plain_files_beside_its_folders_lists() {
    let dir = tempdir().expect("temporary store");
    let mut disk = OnDisk::new(dir.path().to_string_lossy().into_owned());

    disk.app
        .maildir_create(&disk.session, "Archive")
        .expect("create Archive");
    disk.app
        .maildir_create(&disk.session, "Archive/2026")
        .expect("create nested");

    for file in [
        "subscriptions",
        "Archive/dovecot-uidlist",
        "Archive/dovecot-keywords",
    ] {
        fs::write(dir.path().join(file), b"").expect("write sidecar");
    }

    let maildirs = disk
        .app
        .maildir_list(&disk.session)
        .expect("list maildirs")
        .maildirs;
    let names: Vec<_> = maildirs
        .iter()
        .filter_map(|maildir| disk.session.store.relative(maildir.path()))
        .map(|name| name.as_str().to_owned())
        .collect();

    assert_eq!(names, ["Archive", "Archive/2026"]);
}
