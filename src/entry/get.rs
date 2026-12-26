//! # Entry get
//!
//! I/O-free coroutine fetching a Maildir entry by its ID.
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
//! let id = "1700000000.1.M0P1.host";
//! let entry = app.maildir_entry_get(&session, &maildir, id).unwrap();
//!
//! println!("{} bytes at {}", entry.contents().len(), entry.path());
//! # }
//! ```

use core::{error::Error, fmt};

use io_free::io::Io;
use io_fs::FsAsk;
use log::{debug, trace};

use crate::{
    coroutine::{MaildirFsError, MaildirIo, at},
    dovecot::dovecot_table,
    entry::{
        MaildirFullEntry,
        locate::{MaildirEntryLocateError, maildir_entry_locate},
    },
    flag::MaildirFlags,
    maildir::Maildir,
    options::MaildirOptions,
};

/// Failure causes of [`maildir_entry_get`].
#[derive(Clone, Debug)]
pub enum MaildirEntryGetError {
    /// The entry could not be located.
    Locate(MaildirEntryLocateError),
    /// The entry could not be read.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirEntryGetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locate(err) => fmt::Display::fmt(err, f),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirEntryGetError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Locate(err) => err.source(),
            Self::Fs(err) => err.source(),
        }
    }
}

impl From<MaildirEntryLocateError> for MaildirEntryGetError {
    fn from(err: MaildirEntryLocateError) -> Self {
        Self::Locate(err)
    }
}

impl From<MaildirFsError> for MaildirEntryGetError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Locates the entry `id` of `maildir` and reads its contents.
///
/// Its custom keywords are resolved as `options` say, through the
/// `dovecot-keywords` file of `maildir`, read first (a file that cannot
/// be read naming no keyword), and through the keyword header; its
/// headers are not stripped.
pub async fn maildir_entry_get<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    id: &str,
    options: &MaildirOptions,
) -> Result<MaildirFullEntry, MaildirEntryGetError> {
    let table = dovecot_table(io, maildir, options.dovecot_keywords).await?;
    let path = maildir_entry_locate(io, maildir, id).await?.path;
    let contents = io.file_read(path.as_str()).await.map_err(at(&path))?;

    debug!("got entry");
    trace!("path: {path}");

    let mut entry = MaildirFullEntry::from((maildir.entry(path), contents));
    let header = options.keywords_header;
    entry.flags = MaildirFlags::with_keywords(&entry.entry, &entry.contents, &table, header);
    Ok(entry)
}
