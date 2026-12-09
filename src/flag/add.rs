//! # Flags add
//!
//! I/O-free coroutine adding flags to a Maildir entry.
//!
//! ## Example
//!
//! ```rust,no_run
//! # #[cfg(all(feature = "client", feature = "std"))]
//! # {
//! use io_maildir::{
//!     client::{MaildirRun, MaildirSession},
//!     entry::MaildirUnique,
//!     flag::{MaildirFlag, MaildirFlags},
//! };
//!
//! io_free::app! {
//!     fs: io_free_hosts::fs::std;
//! }
//!
//! let mut app = App::new(&());
//! let session = MaildirSession::new("/path/to/root");
//! let maildir = app.maildir_load(&session, "inbox").unwrap();
//!
//! let flags = MaildirFlags::from_iter([MaildirFlag::Seen]);
//! let id = "1700000000.1.M0P1.host";
//! let unique = MaildirUnique::draw();
//! app.maildir_flags_add(&session, &maildir, id, &flags, unique)
//!     .unwrap();
//! # }
//! ```

use core::{error::Error, fmt};

use alloc::string::{String, ToString};

use io_free::io::Io;
use log::debug;

use crate::{
    coroutine::{MaildirFsError, MaildirIo, path_free, rename},
    dovecot::{dovecot_allocate, store::MaildirDovecotStoreError},
    entry::{
        MaildirUnique,
        locate::{MaildirEntryLocateError, maildir_entry_locate},
    },
    flag::{MaildirFlags, has_foreign_info},
    maildir::{Maildir, MaildirSubdir},
    options::MaildirOptions,
    path::MaildirFsPath,
};

/// Failure causes of [`maildir_flags_add`].
#[derive(Clone, Debug)]
pub enum MaildirFlagsAddError {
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

impl fmt::Display for MaildirFlagsAddError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Dovecot(err) => fmt::Display::fmt(err, f),
            Self::Locate(err) => fmt::Display::fmt(err, f),
            Self::ForeignInfo(path) => write!(
                f,
                "Maildir flags add failed: entry {path} carries a non-flag info section"
            ),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirFlagsAddError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Dovecot(err) => err.source(),
            Self::Locate(err) => err.source(),
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirDovecotStoreError> for MaildirFlagsAddError {
    fn from(err: MaildirDovecotStoreError) -> Self {
        Self::Dovecot(err)
    }
}

impl From<MaildirEntryLocateError> for MaildirFlagsAddError {
    fn from(err: MaildirEntryLocateError) -> Self {
        Self::Locate(err)
    }
}

impl From<MaildirFsError> for MaildirFlagsAddError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Adds `flags` to the entry `id` of `maildir`.
///
/// The custom keywords of `flags` are kept as `options` say: given the
/// slot letters of the `dovecot-keywords` file of `maildir`, slots
/// allocated (the file stored when it grows, its temporary file named
/// after `unique`), or dropped. An add preserves every letter the entry
/// carries.
///
/// Entries in `/cur` are renamed with the merged flag set. A `/new`
/// entry moves to `/cur` when its flags change to a nonempty set, and
/// stays in `/new` with its plain logical ID when its flags are cleared.
/// An unchanged entry and an entry in `/tmp` are left untouched, and a
/// rename onto a name another entry holds fails rather than replace it.
pub async fn maildir_flags_add<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    id: &str,
    flags: &MaildirFlags,
    options: &MaildirOptions,
    unique: &MaildirUnique,
) -> Result<(), MaildirFlagsAddError> {
    let mut flags = flags.clone();
    let keywords = flags.drain_keywords();

    if options.dovecot_keywords && !keywords.is_empty() {
        let letters = dovecot_allocate(io, maildir, &keywords, unique).await?;
        flags.extend_letters(letters);
    }

    let merge = |entry: &MaildirFlags| {
        let mut merged = entry.clone();
        merged.extend(flags);
        merged
    };

    flags_rename(io, maildir, id, merge, MaildirFlagsAddError::ForeignInfo).await?;
    debug!("added flags");
    Ok(())
}

/// Renames the entry `id` of `maildir` after the flags `rewrite` gives
/// from the ones it carries, as a flag write does.
///
/// An entry carrying an info section other than `2,<flags>` is refused
/// with `foreign`. An entry in `/tmp` is left untouched, as is a `/new`
/// one whose flags do not change; a `/new` entry whose flags change
/// moves to `/cur`, unless they are cleared, where it stays under its
/// plain id. A name another entry holds fails with
/// [`FsError::AlreadyExists`](io_free::fs::FsError::AlreadyExists) rather
/// than replace it. The id comes from the located name, never from `id`,
/// so a complete name never doubles the suffix.
pub(crate) async fn flags_rename<V, E>(
    io: Io<V>,
    maildir: &Maildir,
    id: &str,
    rewrite: impl FnOnce(&MaildirFlags) -> MaildirFlags,
    foreign: fn(MaildirFsPath) -> E,
) -> Result<(), E>
where
    V: MaildirIo,
    E: From<MaildirEntryLocateError> + From<MaildirFsError>,
{
    let out = maildir_entry_locate(io, maildir, id).await?;

    let separator = maildir.separator;
    let name = out.path.file_name();
    if name.is_some_and(|name| has_foreign_info(name, separator)) {
        return Err(foreign(out.path));
    }

    if out.subdir == MaildirSubdir::Tmp {
        return Ok(());
    }

    let flags = rewrite(&out.flags);
    let new = out.subdir == MaildirSubdir::New;

    if new && flags == out.flags {
        return Ok(());
    }

    let entry = maildir.entry(out.path.clone());
    let id = String::from(entry.id().unwrap_or(id));

    let path = if new && flags.is_empty() {
        maildir.new().join(&id)
    } else {
        let mut name = id;
        name.push(separator);
        name.push_str("2,");
        name.push_str(&flags.to_string());
        maildir.cur().join(&name)
    };

    if path != out.path {
        path_free(io, &path).await?;
    }

    rename(io, &out.path, &path).await?;
    Ok(())
}
