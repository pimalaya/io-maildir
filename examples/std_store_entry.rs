//! # Store an entry
//!
//! Example: store an entry in a Maildir, blocking, on a catalogue over
//! io-free-hosts' std filesystem module.
//!
//! Run with:
//!
//! ```sh
//! cargo run --example std_store_entry
//! ```

use io_maildir::{
    client::{MaildirRun, MaildirSession},
    entry::{MaildirUnique, store::MaildirEntryStoreOutput},
    flag::MaildirFlags,
    maildir::MaildirSubdir,
    path::MaildirFsPath,
};
use tempfile::tempdir;

io_free::app! {
    fs: io_free_hosts::fs::std;
}

fn main() {
    env_logger::init();

    let tmp = tempdir().unwrap();
    let root = MaildirFsPath::new(tmp.path().to_string_lossy().into_owned());

    let mut app = App::new(&());
    let session = MaildirSession::new(root);

    app.maildir_create(&session, "inbox").unwrap();
    let maildir = app.maildir_load(&session, "inbox").unwrap();

    let contents = b"From: alice@example.com\r\nTo: bob@example.com\r\nSubject: Hello\r\n\r\nHello, world!\r\n".to_vec();

    let flags = MaildirFlags::default();
    let subdir = MaildirSubdir::New;
    let unique = MaildirUnique::draw();
    let MaildirEntryStoreOutput { id, path } = app
        .maildir_entry_store(&session, &maildir, subdir, &flags, contents, unique)
        .unwrap();

    println!("Stored entry:");
    println!("  ID:   {id}");
    println!("  Path: {path}");
}
