//! # Client surface
//!
//! A client of its own over the scripted host, checking what the trait
//! methods ask of it.

#![cfg(feature = "client")]

extern crate alloc;

mod scripted;

use alloc::vec::Vec;

use io_free::fs::FsError;
use io_maildir::{
    client::{MaildirClient, error::MaildirClientError},
    entry::MaildirUnique,
    flag::MaildirFlags,
    maildir::{Maildir, MaildirSubdir},
    path::MaildirFsPath,
    store::MaildirStore,
};

use crate::scripted::{Ask, Reply, host, unique};

/// A client of its own, answering every change done, every directory
/// empty and every path missing, counting the unique names it drew.
struct Own {
    store: MaildirStore,
    drawn: u32,
    asks: Vec<Ask>,
}

impl MaildirClient for Own {
    fn run<F, T, E>(&mut self, coroutine: F) -> Result<T, MaildirClientError>
    where
        F: Future<Output = Result<T, E>>,
        MaildirClientError: From<E>,
    {
        let run = host(coroutine, |ask| match ask {
            Ask::DirRead(_) => Reply::Entries(Vec::new()),
            Ask::Meta(_) => Reply::Fail(FsError::NotFound),
            _ => Reply::Done,
        });
        self.asks.extend(run.asks);
        Ok(run.output?)
    }

    fn store(&self) -> &MaildirStore {
        &self.store
    }

    fn unique(&mut self) -> MaildirUnique {
        self.drawn += 1;
        unique()
    }
}

#[test]
fn only_an_operation_writing_a_file_of_its_own_draws_a_unique_name() {
    let store = MaildirStore {
        root: MaildirFsPath::from("root"),
        ..Default::default()
    };
    let mut client = Own {
        store,
        drawn: 0,
        asks: Vec::new(),
    };

    client.maildir_create("inbox").unwrap();
    assert_eq!(client.drawn, 0);
    assert_eq!(client.asks[0], Ask::dir_create("root/inbox"));

    let maildir = Maildir::from_path("root/inbox");
    let flags = MaildirFlags::default();
    let subdir = MaildirSubdir::New;
    let out = client.entry_store(&maildir, subdir, &flags, Vec::new());
    assert_eq!(out.unwrap().id, "1.#4M2P3.host");
    assert_eq!(client.drawn, 1);
}
