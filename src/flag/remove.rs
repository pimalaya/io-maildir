//! # Flags remove
//!
//! I/O-free coroutine removing flags from a Maildir entry.
//!
//! ## Example
//!
//! ```rust,no_run
//! # #[cfg(all(feature = "client", feature = "std"))]
//! # {
//! use io_free::app;
//! use io_maildir::{
//!     client::{MaildirRun, MaildirSession},
//!     flag::{MaildirFlag, MaildirFlags},
//! };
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
//! let flags = MaildirFlags::from_iter([MaildirFlag::Seen]);
//! let id = "1700000000.1.M0P1.host";
//! app.maildir_flags_remove(&session, &maildir, id, &flags).unwrap();
//! # }
//! ```

use core::{error::Error, fmt};

use io_free::io::Io;
use log::debug;

use crate::{
    coroutine::{MaildirFsError, MaildirIo},
    dovecot::{dovecot_lookup, load::MaildirDovecotLoadError},
    entry::locate::MaildirEntryLocateError,
    flag::{MaildirFlags, add::flags_rename},
    maildir::Maildir,
    options::MaildirOptions,
    path::MaildirFsPath,
};

/// Failure causes of [`maildir_flags_remove`].
#[derive(Clone, Debug)]
pub enum MaildirFlagsRemoveError {
    /// The keyword file could not be read.
    Dovecot(MaildirDovecotLoadError),
    /// The entry could not be located.
    Locate(MaildirEntryLocateError),
    /// The entry carries an info section other than `2,<flags>`, such
    /// as an experimental `:1,` one, which a flag write would lose.
    ForeignInfo(MaildirFsPath),
    /// The rename failed.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirFlagsRemoveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Dovecot(err) => fmt::Display::fmt(err, f),
            Self::Locate(err) => fmt::Display::fmt(err, f),
            Self::ForeignInfo(path) => write!(
                f,
                "Maildir flags remove failed: entry {path} carries a non-flag info section"
            ),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirFlagsRemoveError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Dovecot(err) => err.source(),
            Self::Locate(err) => err.source(),
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirDovecotLoadError> for MaildirFlagsRemoveError {
    fn from(err: MaildirDovecotLoadError) -> Self {
        Self::Dovecot(err)
    }
}

impl From<MaildirEntryLocateError> for MaildirFlagsRemoveError {
    fn from(err: MaildirEntryLocateError) -> Self {
        Self::Locate(err)
    }
}

impl From<MaildirFsError> for MaildirFlagsRemoveError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Removes `flags` from the entry `id` of `maildir`.
///
/// The custom keywords of `flags` are looked up as `options` say: the
/// slot letters the `dovecot-keywords` file of `maildir` names them by
/// are removed, a keyword it does not name being on no entry, so no
/// slot is allocated; without the option they are dropped. A remove
/// preserves every letter it does not name.
///
/// Entries in `/cur` are renamed with the remaining flags. A `/new`
/// entry moves to `/cur` when its flags change to a nonempty set, and
/// stays in `/new` with its plain logical ID when its flags are cleared.
/// An unchanged entry and an entry in `/tmp` are left untouched, and a
/// rename onto a name another entry holds fails rather than replace it.
pub async fn maildir_flags_remove<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    id: &str,
    flags: &MaildirFlags,
    options: &MaildirOptions,
) -> Result<(), MaildirFlagsRemoveError> {
    let mut flags = flags.clone();
    let keywords = flags.drain_keywords();

    if options.dovecot_keywords && !keywords.is_empty() {
        let letters = dovecot_lookup(io, maildir, &keywords).await?;
        flags.extend_letters(letters);
    }

    let remove = |entry: &MaildirFlags| {
        let mut left = entry.clone();
        left.difference(&flags);
        left
    };

    flags_rename(
        io,
        maildir,
        id,
        remove,
        MaildirFlagsRemoveError::ForeignInfo,
    )
    .await?;
    debug!("removed flags");
    Ok(())
}
