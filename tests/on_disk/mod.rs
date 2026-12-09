//! # On-disk catalogue
//!
//! [`OnDisk`]: a catalogue over io-free-hosts' std filesystem module, and
//! the session of a store rooted in a temporary directory.

#![allow(dead_code)]

use io_maildir::{client::MaildirSession, path::MaildirFsPath};

io_free::app! {
    fs: io_free_hosts::fs::std;
}

/// The catalogue the commands run on, and the session they are lent.
pub struct OnDisk {
    /// The catalogue.
    pub app: App<'static>,
    /// The session of the store.
    pub session: MaildirSession,
}

impl OnDisk {
    /// Builds the catalogue, and the session of the store rooted at
    /// `root`.
    pub fn new(root: impl Into<MaildirFsPath>) -> Self {
        Self {
            app: App::new(&()),
            session: MaildirSession::new(root),
        }
    }
}
