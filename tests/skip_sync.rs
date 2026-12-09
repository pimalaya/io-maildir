//! # Skipped syncs
//!
//! A delivery on a catalogue whose filesystem module acknowledges the
//! flushes without flushing, as a bulk import may choose.

#![cfg(all(feature = "client", feature = "std"))]

mod on_disk;

use std::fs;

use io_maildir::{
    client::{MaildirRun, MaildirSession},
    entry::{MaildirUnique, store::MaildirEntryStoreOutput},
    flag::MaildirFlags,
    maildir::MaildirSubdir,
};
use tempfile::tempdir;

use crate::on_disk::OnDisk;

/// An fs module flushing nothing: io-free-hosts' own, the flush requests
/// acknowledged without reaching the disk.
mod unsynced {
    use io_free::{
        app::{self, Serve},
        buffer::HostBuffers,
        fs::{Fs, FsIo, FsYield, dir::FsDirSync, file::FsFileSync},
        pump::Answer,
        slot,
        vocab::Yields,
    };
    use io_free_hosts::fs::std::FsHostStd;

    pub struct FsUnsynced(FsHostStd);

    impl app::Module<'_> for FsUnsynced {
        type Vocab = Fs;
        type View = ();

        fn new((): ()) -> Self {
            Self(FsHostStd::new())
        }
    }

    impl<V: FsIo> Serve<Fs, V> for FsUnsynced {
        fn serve<B: HostBuffers>(&mut self, ask: FsYield, answer: Answer<'_, V, B>) {
            match ask {
                FsYield::FileSync(_) => answer.reply(<V as Yields<FsFileSync>>::reply(Ok(()))),
                FsYield::DirSync(_) => answer.reply(<V as Yields<FsDirSync>>::reply(Ok(()))),
                ask => self.0.serve(ask, answer),
            }
        }
    }

    pub type Module<'a> = FsUnsynced;

    pub type Slot = slot::Fs;
}

/// A catalogue whose fs module acknowledges the flushes without flushing.
mod skipping {
    io_free::app! {
        fs: crate::unsynced;
    }
}

/// Delivers `hello` into the Maildir at the store root of `session`.
fn deliver(app: &mut impl MaildirRun, session: &MaildirSession) {
    let maildir = app.maildir_load(session, "").unwrap();
    let flags = MaildirFlags::default();
    let contents = b"hello".to_vec();
    let unique = MaildirUnique::draw();

    let MaildirEntryStoreOutput { path, .. } = app
        .maildir_entry_store(
            session,
            &maildir,
            MaildirSubdir::New,
            &flags,
            contents,
            unique,
        )
        .unwrap();
    assert_eq!(fs::read(path.as_str()).unwrap(), b"hello");
}

#[test]
fn a_delivery_completes_with_and_without_the_flushes() {
    for skip in [false, true] {
        let dir = tempdir().unwrap();
        for subdir in ["cur", "new", "tmp"] {
            fs::create_dir_all(dir.path().join(subdir)).unwrap();
        }

        let mut disk = OnDisk::new(dir.path().to_string_lossy().into_owned());

        match skip {
            false => deliver(&mut disk.app, &disk.session),
            true => deliver(&mut skipping::App::new(&()), &disk.session),
        }
    }
}
