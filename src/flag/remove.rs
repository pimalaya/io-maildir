//! I/O-free coroutine removing flags from a Maildir entry.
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
//! let flags = MaildirFlags::from_iter([MaildirFlag::Seen]);
//! client.flags_remove(&maildir, "1700000000.1.M0P1.host", &flags).unwrap();
//! ```

use io_free::io::Io;
use log::debug;
use thiserror::Error;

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
#[derive(Clone, Debug, Error)]
pub enum MaildirFlagsRemoveError {
    /// The keyword file could not be read.
    #[error(transparent)]
    Dovecot(#[from] MaildirDovecotLoadError),
    /// The entry could not be located.
    #[error(transparent)]
    Locate(#[from] MaildirEntryLocateError),
    /// The entry carries an info section other than `2,<flags>`, such
    /// as an experimental `:1,` one, which a flag write would lose.
    #[error("Maildir flags remove failed: entry {0} carries a non-flag info section")]
    ForeignInfo(MaildirFsPath),
    /// The rename failed.
    #[error(transparent)]
    Fs(#[from] MaildirFsError),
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
/// An unchanged entry and an entry in `/tmp` are left untouched.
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

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use io_free::fs::FsKind;

    use crate::{
        coroutine::script::*,
        flag::{
            MaildirFlag,
            add::tests::{FILE, IO, maildir, renames},
            remove::*,
        },
    };

    /// Removes `flags` from `id` in a Maildir holding `files`, telling
    /// the outcome and the requests asked.
    fn remove(
        id: &str,
        flags: MaildirFlags,
        files: &[(&str, FsKind)],
    ) -> (Result<(), MaildirFlagsRemoveError>, Vec<Ask>) {
        let maildir = maildir();
        let options = MaildirOptions::default();
        let coroutine = maildir_flags_remove(IO, &maildir, id, &flags, &options);
        let run = tree(coroutine, &[files]);
        (run.output, run.asks)
    }

    fn flagged() -> MaildirFlags {
        MaildirFlags::from_iter([MaildirFlag::Flagged])
    }

    #[test]
    fn new_subdir_returns_noop_ok() {
        let (out, asks) = remove("abc", MaildirFlags::default(), &[("root/new/abc", FILE)]);
        out.unwrap();
        assert!(renames(&asks).is_empty());
    }

    #[test]
    fn flagged_new_entry_removing_last_flag_stays_new_with_plain_name() {
        let (out, asks) = remove("abc", flagged(), &[("root/new/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/new/abc:2,F", "root/new/abc")]);
    }

    #[test]
    fn flagged_new_entry_preserves_remaining_flags_in_cur() {
        let (out, asks) = remove("abc", flagged(), &[("root/new/abc:2,FSx", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks)[0].1, "root/cur/abc:2,Sx");
    }

    #[test]
    fn full_basename_uses_logical_id_once() {
        let (out, asks) = remove("abc:2,F", flagged(), &[("root/cur/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks)[0].1, "root/cur/abc:2,");
    }
}
