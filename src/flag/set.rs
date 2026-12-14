//! # Flags set
//!
//! I/O-free coroutine replacing the flags of a Maildir entry.
//!
//! ## Example
//!
//! ```rust,no_run
//! # #[cfg(all(feature = "client", feature = "std"))]
//! # {
//! use io_free::app;
//! use io_maildir::{
//!     client::{MaildirRun, MaildirSession},
//!     entry::MaildirUnique,
//!     flag::{MaildirFlag, MaildirFlags},
//! };
//!
//! app! {
//!     fs: io_fs_std;
//! }
//!
//! let mut app = App::new(&());
//! let session = MaildirSession::new("/path/to/root");
//! let maildir = app.maildir_load(&session, "inbox").unwrap();
//!
//! let flags = [MaildirFlag::Seen, MaildirFlag::Flagged];
//! let flags = MaildirFlags::from_iter(flags);
//! let id = "1700000000.1.M0P1.host";
//! let unique = MaildirUnique::draw();
//! app.maildir_flags_set(&session, &maildir, id, &flags, unique)
//!     .unwrap();
//! # }
//! ```

use core::{error::Error, fmt};

use io_free::io::Io;
use log::debug;

use crate::{
    coroutine::{MaildirFsError, MaildirIo},
    dovecot::{dovecot_allocate, store::MaildirDovecotStoreError},
    entry::{MaildirUnique, locate::MaildirEntryLocateError},
    flag::{MaildirFlags, add::flags_rename},
    maildir::Maildir,
    options::MaildirOptions,
    path::MaildirFsPath,
};

/// Failure causes of [`maildir_flags_set`].
#[derive(Clone, Debug)]
pub enum MaildirFlagsSetError {
    /// The slots of the keywords could not be allocated.
    Dovecot(MaildirDovecotStoreError),
    /// The entry could not be located.
    Locate(MaildirEntryLocateError),
    /// The entry carries an info section other than `2,<flags>`, such
    /// as an experimental `:1,` one, which a flag write would lose.
    ForeignInfo(MaildirFsPath),
    /// The rename failed.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirFlagsSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Dovecot(err) => fmt::Display::fmt(err, f),
            Self::Locate(err) => fmt::Display::fmt(err, f),
            Self::ForeignInfo(path) => write!(
                f,
                "Maildir flags set failed: entry {path} carries a non-flag info section"
            ),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirFlagsSetError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Dovecot(err) => err.source(),
            Self::Locate(err) => err.source(),
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirDovecotStoreError> for MaildirFlagsSetError {
    fn from(err: MaildirDovecotStoreError) -> Self {
        Self::Dovecot(err)
    }
}

impl From<MaildirEntryLocateError> for MaildirFlagsSetError {
    fn from(err: MaildirEntryLocateError) -> Self {
        Self::Locate(err)
    }
}

impl From<MaildirFsError> for MaildirFlagsSetError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Replaces the flags of the entry `id` of `maildir` by `flags`.
///
/// The custom keywords of `flags` are kept as `options` say, as an add
/// keeps them. The info section is rebuilt from the given set alone:
/// unlike an add or a remove, any letter the entry carried and the set
/// does not name, a dovecot keyword slot included, is dropped.
///
/// Entries in `/cur` are renamed with the new flag set. A `/new` entry
/// moves to `/cur` when its flags change to a nonempty set, and stays in
/// `/new` under its plain logical ID when cleared. An unchanged entry
/// and an entry in `/tmp` are left untouched, and a rename onto a name
/// another entry holds fails rather than replace it.
pub async fn maildir_flags_set<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    id: &str,
    flags: &MaildirFlags,
    options: &MaildirOptions,
    unique: &MaildirUnique,
) -> Result<(), MaildirFlagsSetError> {
    let mut flags = flags.clone();
    let keywords = flags.drain_keywords();

    if options.dovecot_keywords && !keywords.is_empty() {
        let letters = dovecot_allocate(io, maildir, &keywords, unique).await?;
        flags.extend_letters(letters);
    }

    let replace = |_: &MaildirFlags| flags;
    flags_rename(io, maildir, id, replace, MaildirFlagsSetError::ForeignInfo).await?;
    debug!("set flags");
    Ok(())
}
