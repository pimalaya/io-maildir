//! I/O-free coroutine replacing the flags of a Maildir entry.
//!
//! # Example
//!
//! ```rust,no_run
//! use io_maildir::{
//!     client::{MaildirClient, MaildirClientStd},
//!     flag::{MaildirFlag, MaildirFlags},
//! };
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//! let maildir = client.maildir_load("inbox").unwrap();
//!
//! let flags = [MaildirFlag::Seen, MaildirFlag::Flagged];
//! let flags = MaildirFlags::from_iter(flags);
//! client.flags_set(&maildir, "1700000000.1.M0P1.host", &flags).unwrap();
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

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use io_free::fs::FsKind;

    use crate::{
        coroutine::script::*,
        flag::{
            MaildirFlag,
            add::tests::{FILE, IO, maildir, renames},
            set::*,
        },
    };

    fn seen() -> MaildirFlags {
        MaildirFlags::from_iter([MaildirFlag::Seen])
    }

    /// Replaces the flags of `id` by `flags` in a Maildir holding
    /// `files`, telling the outcome and the requests asked.
    fn set(
        id: &str,
        flags: MaildirFlags,
        files: &[(&str, FsKind)],
    ) -> (Result<(), MaildirFlagsSetError>, Vec<Ask>) {
        let maildir = maildir();
        let options = MaildirOptions::default();
        let unique = unique();
        let coroutine = maildir_flags_set(IO, &maildir, id, &flags, &options, &unique);
        let run = tree(coroutine, &[files]);
        (run.output, run.asks)
    }

    #[test]
    fn cur_subdir_renames_with_the_new_flags() {
        let (out, asks) = set("abc", seen(), &[("root/cur/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/cur/abc:2,F", "root/cur/abc:2,S")]);
    }

    #[test]
    fn cur_subdir_replaces_the_letters_the_set_does_not_name() {
        let mut flags = seen();
        flags.extend_letters(['c']);
        let (out, asks) = set("abc", flags, &[("root/cur/abc:2,FXab", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks)[0].1, "root/cur/abc:2,Sc");
    }

    #[test]
    fn new_subdir_renames_into_cur() {
        let (out, asks) = set("abc", seen(), &[("root/new/abc", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/new/abc", "root/cur/abc:2,S")]);
    }

    #[test]
    fn new_subdir_without_flags_returns_noop_ok() {
        let (out, asks) = set("abc", MaildirFlags::default(), &[("root/new/abc", FILE)]);
        out.unwrap();
        assert!(renames(&asks).is_empty());
    }

    #[test]
    fn flagged_new_entry_set_empty_clears_suffix_and_stays_new() {
        let empty = MaildirFlags::default();
        let (out, asks) = set("abc", empty, &[("root/new/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/new/abc:2,F", "root/new/abc")]);
    }

    #[test]
    fn full_basename_uses_logical_id_once() {
        let (out, asks) = set("abc:2,F", seen(), &[("root/cur/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks)[0].1, "root/cur/abc:2,S");
    }

    #[test]
    fn tmp_subdir_returns_noop_ok() {
        let (out, asks) = set("abc", seen(), &[("root/tmp/abc", FILE)]);
        out.unwrap();
        assert!(renames(&asks).is_empty());
    }
}
