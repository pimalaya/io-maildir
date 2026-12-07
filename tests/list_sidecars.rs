//! # Listing sidecars
//!
//! A store listing skips the plain files beside its folders.

#![cfg(feature = "std")]

use std::fs;

use io_maildir::client::{MaildirClient, std::MaildirClientStd};
use tempfile::tempdir;

#[test]
fn a_store_holding_plain_files_beside_its_folders_lists() {
    let dir = tempdir().expect("temporary store");
    let mut client = MaildirClientStd::new(dir.path().to_string_lossy().into_owned());

    client.maildir_create("Archive").expect("create Archive");
    client
        .maildir_create("Archive/2026")
        .expect("create nested");

    for file in [
        "subscriptions",
        "Archive/dovecot-uidlist",
        "Archive/dovecot-keywords",
    ] {
        fs::write(dir.path().join(file), b"").expect("write sidecar");
    }

    let maildirs = client.maildir_list().expect("list maildirs").maildirs;
    let names: Vec<_> = maildirs
        .iter()
        .filter_map(|maildir| client.store.relative(maildir.path()))
        .map(|name| name.as_str().to_owned())
        .collect();

    assert_eq!(names, ["Archive", "Archive/2026"]);
}
