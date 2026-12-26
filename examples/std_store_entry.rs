//! # Store an entry
//!
//! Example: store an entry in a Maildir, blocking, on a catalogue over
//! io-fs-std's filesystem module, io-env-std's and io-time-std's modules
//! answering the inputs of its name.
//!
//! Run with:
//!
//! ```sh
//! cargo run --example std_store_entry
//! ```

use io_free::app;
use io_maildir::{
    client::{MaildirRun, MaildirSession},
    entry::store::MaildirEntryStoreOutput,
    flag::MaildirFlags,
    maildir::MaildirSubdir,
    path::MaildirFsPath,
};
use tempfile::tempdir;

app! {
    env: io_env_std;
    fs: io_fs_std;
    time: io_time_std;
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
    let MaildirEntryStoreOutput { id, path } = app
        .maildir_entry_store(&session, &maildir, subdir, &flags, contents)
        .unwrap();

    println!("Stored entry:");
    println!("  ID:   {id}");
    println!("  Path: {path}");
}
