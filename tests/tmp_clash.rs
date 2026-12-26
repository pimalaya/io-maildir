//! # A temporary file already there
//!
//! A delivery whose name another file already holds under `tmp/` fails
//! naming it, on a real disk.
//!
//! The name is predicted: the catalogue answers a fixed wall clock,
//! process id and host name, and the counter is learnt from a first
//! delivery. The counter is shared by every delivery of the process, so
//! this binary holds this one test alone.

#![cfg(all(feature = "client", feature = "std"))]

use std::{fs, path::Path};

use io_fs::FsError;
use io_maildir::{
    client::{MaildirRun, MaildirSession, error::MaildirClientError},
    entry::store::MaildirEntryStoreError,
    flag::MaildirFlags,
    maildir::MaildirSubdir,
};
use tempfile::tempdir;

/// An env module answering the host name `host` and the process id 3.
mod fixed_env {
    use io_env::{Env, EnvGet, EnvHomeGet, EnvHostnameGet, EnvIo, EnvPidGet, EnvSlot, EnvYield};
    use io_free::{
        app::{self, Serve},
        buffer::HostBuffers,
        pump::Answer,
        vocab::Yields,
    };

    pub struct EnvFixed;

    impl app::Module<'_> for EnvFixed {
        type Vocab = Env;
        type View = ();

        fn new((): ()) -> Self {
            Self
        }
    }

    impl<V: EnvIo> Serve<Env, V> for EnvFixed {
        fn serve<B: HostBuffers>(&mut self, ask: EnvYield, answer: Answer<'_, V, B>) {
            match ask {
                EnvYield::Get(_) => answer.reply(<V as Yields<EnvGet>>::reply(Ok(None))),
                EnvYield::HomeGet(()) => answer.reply(<V as Yields<EnvHomeGet>>::reply(Ok(None))),
                EnvYield::HostnameGet(()) => {
                    answer.reply(<V as Yields<EnvHostnameGet>>::reply("host".into()));
                }
                EnvYield::PidGet(()) => answer.reply(<V as Yields<EnvPidGet>>::reply(3)),
            }
        }
    }

    pub type Module<'a> = EnvFixed;

    pub type Slot = EnvSlot;
}

/// A time module whose clocks read 1 s 2 ns and whose sleeps end at once.
mod fixed_time {
    use core::time::Duration;

    use io_free::{
        app::{self, Serve},
        buffer::HostBuffers,
        pump::Answer,
        vocab::Yields,
    };
    use io_time::{Time, TimeIo, TimeNow, TimeSleep, TimeSlot, TimeWall, TimeYield};

    pub struct TimeFixed;

    impl app::Module<'_> for TimeFixed {
        type Vocab = Time;
        type View = ();

        fn new((): ()) -> Self {
            Self
        }
    }

    impl<V: TimeIo + Yields<TimeWall>> Serve<Time, V> for TimeFixed {
        fn serve<B: HostBuffers>(&mut self, ask: TimeYield, answer: Answer<'_, V, B>) {
            let time = Duration::new(1, 2);

            match ask {
                TimeYield::Now(()) => answer.reply(<V as Yields<TimeNow>>::reply(time)),
                TimeYield::Wall(()) => answer.reply(<V as Yields<TimeWall>>::reply(time)),
                TimeYield::Sleep(_) => answer.reply(<V as Yields<TimeSleep>>::reply(Ok(()))),
            }
        }
    }

    pub type Module<'a> = TimeFixed;

    pub type Slot = TimeSlot;
}

/// A catalogue over io-fs-std's filesystem module naming every delivery
/// after the same clock, process and host.
mod fixed {
    use io_free::app;

    app! {
        env: crate::fixed_env;
        fs: io_fs_std;
        time: crate::fixed_time;
    }
}

fn maildir_at(path: &Path) {
    for subdir in ["cur", "new", "tmp"] {
        fs::create_dir_all(path.join(subdir)).unwrap();
    }
}

fn names(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).unwrap();
    entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[test]
fn a_tmp_file_already_there_fails_the_delivery_naming_it() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    maildir_at(root);
    maildir_at(&root.join("scratch"));

    let mut app = fixed::App::new(&());
    let session = MaildirSession::new(root.to_string_lossy().into_owned());
    let scratch = app.maildir_load(&session, "scratch").unwrap();
    let flags = MaildirFlags::default();
    let first = app
        .maildir_entry_store(&session, &scratch, MaildirSubdir::New, &flags, vec![])
        .unwrap();

    let counter = first.id.strip_prefix("1.#").unwrap();
    let counter = counter.strip_suffix("M2P3.host").unwrap();
    let counter = u32::from_str_radix(counter, 16).unwrap() + 1;

    let tmp = root.join(format!("tmp/1.#{counter:x}M2P3.host"));
    fs::write(&tmp, b"first").unwrap();

    let maildir = app.maildir_load(&session, "").unwrap();
    let err = app
        .maildir_entry_store(
            &session,
            &maildir,
            MaildirSubdir::New,
            &flags,
            b"second".to_vec(),
        )
        .unwrap_err();

    let MaildirClientError::EntryStore(MaildirEntryStoreError::Fs(err)) = err else {
        panic!("expected a filesystem error, got {err:?}");
    };
    assert!(matches!(err.err, FsError::AlreadyExists), "{err:?}");
    assert_eq!(Path::new(err.path.as_str()), tmp);
    assert_eq!(fs::read(&tmp).unwrap(), b"first");
    assert!(names(&root.join("new")).is_empty());
}
