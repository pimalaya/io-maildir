//! # On-disk catalogue
//!
//! [`OnDisk`]: a catalogue over io-fs-std's filesystem module, and
//! the session of a store rooted in a temporary directory.

#![allow(dead_code)]

use io_free::app;
use io_maildir::{client::MaildirSession, path::MaildirFsPath};

app! {
    fs: io_fs_std;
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
