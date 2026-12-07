//! # Skipped syncs
//!
//! What the client does when told to skip the flushes.

#![cfg(feature = "std")]

use std::{fs, path::Path};

use io_free::{fs::Fs, io::Io};
use io_maildir::{
    client::{MaildirClient, std::MaildirClientStd},
    coroutine::MaildirFsError,
    entry::store::MaildirEntryStoreOutput,
    flag::MaildirFlags,
    maildir::MaildirSubdir,
    path::MaildirFsPath,
};
use tempfile::tempdir;

/// Asks for a file sync then a directory sync of `root/missing`.
async fn syncs(io: Io<Fs>, root: &Path) -> Result<(), MaildirFsError> {
    let path = root.join("missing").to_string_lossy().into_owned();
    let path = MaildirFsPath::from(path);
    let fail = |err| MaildirFsError::new(path.clone(), err);

    io.file_sync(path.as_str()).await.map_err(fail)?;
    io.dir_sync(path.as_str()).await.map_err(fail)?;
    Ok(())
}

#[test]
fn skip_sync_acknowledges_the_requests_without_touching_the_path() {
    let dir = tempdir().unwrap();
    let mut client = MaildirClientStd::new(dir.path().to_string_lossy().into_owned());

    let err = client
        .run(syncs(Io::new(), dir.path()))
        .unwrap_err()
        .to_string();
    assert!(err.contains("missing"), "{err}");

    client.skip_sync = true;
    client.run(syncs(Io::new(), dir.path())).unwrap();
}

#[test]
fn a_delivery_completes_with_and_without_the_flushes() {
    for skip_sync in [false, true] {
        let dir = tempdir().unwrap();
        for subdir in ["cur", "new", "tmp"] {
            fs::create_dir_all(dir.path().join(subdir)).unwrap();
        }

        let mut client = MaildirClientStd::new(dir.path().to_string_lossy().into_owned());
        client.skip_sync = skip_sync;
        let maildir = client.maildir_load("").unwrap();

        let MaildirEntryStoreOutput { path, .. } = client
            .entry_store(
                &maildir,
                MaildirSubdir::New,
                &MaildirFlags::default(),
                b"hello".to_vec(),
            )
            .unwrap();
        assert_eq!(fs::read(path.as_str()).unwrap(), b"hello");
    }
}
