//! # On-disk catalogue
//!
//! [`OnDisk`]: a catalogue over io-fs-std's filesystem module, with
//! io-env-std's and io-time-std's modules naming the deliveries, and
//! the session of a store rooted in a temporary directory.

#![allow(dead_code)]

use io_free::app;
use io_maildir::{client::MaildirSession, path::MaildirFsPath};

app! {
    env: io_env_std;
    fs: io_fs_std;
    time: io_time_std;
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
