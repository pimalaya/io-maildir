//! # Store an entry
//!
//! Example: store an entry in a Maildir synchronously.
//!
//! Run with:
//!
//! ```sh
//! cargo run --example std_store_entry
//! ```

use io_maildir::{
    client::{MaildirClient, std::MaildirClientStd},
    entry::store::MaildirEntryStoreOutput,
    flag::MaildirFlags,
    maildir::MaildirSubdir,
    path::MaildirFsPath,
};
use tempfile::tempdir;

fn main() {
    env_logger::init();

    let tmp = tempdir().unwrap();
    let root = MaildirFsPath::new(tmp.path().to_string_lossy().into_owned());

    let mut client = MaildirClientStd::new(root);

    client.maildir_create("inbox").unwrap();
    let maildir = client.maildir_load("inbox").unwrap();

    let contents = b"From: alice@example.com\r\nTo: bob@example.com\r\nSubject: Hello\r\n\r\nHello, world!\r\n".to_vec();

    let flags = MaildirFlags::default();
    let MaildirEntryStoreOutput { id, path } = client
        .entry_store(&maildir, MaildirSubdir::New, &flags, contents)
        .unwrap();

    println!("Stored entry:");
    println!("  ID:   {id}");
    println!("  Path: {path}");
}
