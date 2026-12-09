//! # Commands
//!
//! The commands on scripted catalogues, blocking and asynchronous: what
//! they take from the session and the unique inputs they are given.

#![cfg(feature = "client")]

extern crate alloc;

mod scripted;

use core::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

use alloc::{boxed::Box, vec::Vec};

use io_free::fs::FsError;
use io_maildir::{
    client::{MaildirRun, MaildirRunAsync, MaildirSession},
    flag::MaildirFlags,
    maildir::{Maildir, MaildirSubdir},
    path::MaildirFsPath,
    store::MaildirStore,
};

use crate::scripted::{Ask, Reply, unique};

mod blocking {
    io_free::app! {
        fs: crate::scripted::fs;
    }
}

mod futures {
    io_free::app_async! {
        fs: crate::scripted::fs;
    }
}

/// Answers every change done, every directory empty and every path
/// missing.
fn answer(ask: &Ask) -> Reply {
    match ask {
        Ask::DirRead(_) => Reply::Entries(Vec::new()),
        Ask::Meta(_) => Reply::Fail(FsError::NotFound),
        _ => Reply::Done,
    }
}

fn session() -> MaildirSession {
    let store = MaildirStore {
        root: MaildirFsPath::from("root"),
        ..Default::default()
    };

    MaildirSession {
        store,
        options: Default::default(),
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());

    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
            return output;
        }
    }
}

/// A name resolves under the session's store, and a delivery is named
/// after the unique inputs it is given.
#[test]
fn the_commands_take_the_store_of_the_session_and_the_unique_given() {
    let mut app = blocking::App::new(&());
    app.modules.fs.answer = Box::new(answer);
    let session = session();

    app.maildir_create(&session, "inbox").unwrap();
    assert_eq!(app.modules.fs.asks[0], Ask::dir_create("root/inbox"));

    let maildir = Maildir::from_path("root/inbox");
    let flags = MaildirFlags::default();
    let subdir = MaildirSubdir::New;
    let out = app.maildir_entry_store(&session, &maildir, subdir, &flags, Vec::new(), unique());
    assert_eq!(out.unwrap().id, "1.#4M2P3.host");
}

/// The asynchronous commands run the same coroutines, through the same
/// module, as the blocking ones.
#[test]
fn the_commands_run_as_futures() {
    let mut app = futures::App::new(&());
    app.modules.fs.answer = Box::new(answer);
    let session = session();

    block_on(app.maildir_create(&session, "inbox")).unwrap();
    assert_eq!(app.modules.fs.asks[0], Ask::dir_create("root/inbox"));

    let maildir = Maildir::from_path("root/inbox");
    let flags = MaildirFlags::default();
    let subdir = MaildirSubdir::New;
    let store = app.maildir_entry_store(&session, &maildir, subdir, &flags, Vec::new(), unique());
    assert_eq!(block_on(store).unwrap().id, "1.#4M2P3.host");
}
