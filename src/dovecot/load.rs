//! # Dovecot keywords load
//!
//! I/O-free coroutine reading the `dovecot-keywords` slot table at the
//! root of a Maildir. Returns an empty table when the file is absent.
//!
//! ## Example
//!
//! ```rust,no_run
//! # #[cfg(all(feature = "client", feature = "std"))]
//! # {
//! use io_free::app;
//! use io_maildir::client::{MaildirRun, MaildirSession};
//!
//! app! {
//!     env: io_env_std;
//!     fs: io_fs_std;
//!     time: io_time_std;
//! }
//!
//! let mut app = App::new(&());
//! let session = MaildirSession::new("/path/to/root");
//! let maildir = app.maildir_load(&session, "inbox").unwrap();
//!
//! for (letter, keyword) in app.maildir_dovecot_load(&maildir).unwrap() {
//!     println!("{letter} = {keyword}");
//! }
//! # }
//! ```

use core::{error::Error, fmt, str};

use alloc::{collections::BTreeMap, string::String};

use io_free::io::Io;
use io_fs::{FsAsk, path::FsKind};
use log::debug;

use crate::{
    coroutine::{MaildirFsError, MaildirIo, at, is_kind},
    dovecot::{FILENAME, utils::parse_dovecot_keywords},
    maildir::Maildir,
};

/// Failure causes of [`maildir_dovecot_load`].
#[derive(Clone, Debug)]
pub enum MaildirDovecotLoadError {
    /// The file could not be read.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirDovecotLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirDovecotLoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
        }
    }
}

impl From<MaildirFsError> for MaildirDovecotLoadError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Loads the `dovecot-keywords` slot table of `maildir`.
///
/// A path that is no regular file names no keyword: the table is empty.
/// Lines that are no slot are skipped, as is a file that is not UTF-8.
pub async fn maildir_dovecot_load<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
) -> Result<BTreeMap<char, String>, MaildirDovecotLoadError> {
    let path = maildir.path().join(FILENAME);

    if !is_kind(io, &path, FsKind::File).await? {
        debug!("no dovecot-keywords file, empty table");
        return Ok(BTreeMap::new());
    }

    let bytes = io.file_read(path.as_str()).await.map_err(at(&path))?;
    let table = parse_dovecot_keywords(str::from_utf8(&bytes).unwrap_or(""));
    debug!("loaded {} dovecot keywords", table.len());

    Ok(table)
}
