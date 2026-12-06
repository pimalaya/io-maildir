//! I/O-free coroutine adding flags to a Maildir entry.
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
//! client.flags_add(&maildir, "1700000000.1.M0P1.host", &flags).unwrap();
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

#[cfg(test)]
pub(crate) mod tests {
    use alloc::vec::Vec;

    use io_free::fs::{Fs, FsKind};

    use crate::{
        coroutine::script::*,
        flag::{MaildirFlag, add::*},
    };

    pub(crate) const IO: Io<Fs> = Io::new();
    pub(crate) const FILE: FsKind = FsKind::File;

    pub(crate) fn maildir() -> Maildir {
        Maildir::from_path("root")
    }

    fn seen() -> MaildirFlags {
        MaildirFlags::from_iter([MaildirFlag::Seen])
    }

    /// The renames among `asks`.
    pub(crate) fn renames(asks: &[Ask]) -> Vec<(&str, &str)> {
        let renames = asks.iter().filter_map(|ask| match ask {
            Ask::Rename(from, to) => Some((from.as_str(), to.as_str())),
            _ => None,
        });
        renames.collect()
    }

    /// Adds `flags` to `id` in a Maildir holding `files`, telling the
    /// outcome and the requests asked.
    fn add(
        id: &str,
        flags: MaildirFlags,
        files: &[(&str, FsKind)],
    ) -> (Result<(), MaildirFlagsAddError>, Vec<Ask>) {
        let maildir = maildir();
        let options = MaildirOptions::default();
        let unique = unique();
        let coroutine = maildir_flags_add(IO, &maildir, id, &flags, &options, &unique);
        let run = tree(coroutine, &[files]);
        (run.output, run.asks)
    }

    #[test]
    fn cur_subdir_renames_with_merged_flags() {
        let (out, asks) = add("abc", seen(), &[("root/cur/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/cur/abc:2,F", "root/cur/abc:2,FS")]);
    }

    #[test]
    fn new_subdir_renames_into_cur() {
        let (out, asks) = add("abc", seen(), &[("root/new/abc", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/new/abc", "root/cur/abc:2,S")]);
    }

    #[test]
    fn new_subdir_without_flags_returns_noop_ok() {
        let (out, asks) = add("abc", MaildirFlags::default(), &[("root/new/abc", FILE)]);
        out.unwrap();
        assert!(renames(&asks).is_empty());
    }

    #[test]
    fn flagged_new_entry_adds_flags_and_moves_to_cur() {
        let (out, asks) = add("abc", seen(), &[("root/new/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/new/abc:2,F", "root/cur/abc:2,FS")]);
    }

    #[test]
    fn adding_an_existing_new_flag_leaves_the_entry_untouched() {
        let flagged = MaildirFlags::from_iter([MaildirFlag::Flagged]);
        let (out, asks) = add("abc", flagged, &[("root/new/abc:2,F", FILE)]);
        out.unwrap();
        assert!(renames(&asks).is_empty());
    }

    #[test]
    fn full_basename_uses_logical_id_once() {
        let (out, asks) = add("abc:2,F", seen(), &[("root/cur/abc:2,F", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks)[0].1, "root/cur/abc:2,FS");
    }

    #[test]
    fn tmp_subdir_returns_noop_ok() {
        let (out, asks) = add("abc", seen(), &[("root/tmp/abc", FILE)]);
        out.unwrap();
        assert!(renames(&asks).is_empty());
    }

    #[test]
    fn an_experimental_info_section_is_refused_not_rewritten() {
        let (out, asks) = add("abc", seen(), &[("root/cur/abc:1,experimental", FILE)]);
        let err = out.unwrap_err();
        assert!(matches!(err, MaildirFlagsAddError::ForeignInfo(_)), "{err}");
        assert!(renames(&asks).is_empty());
    }

    #[test]
    fn a_keyword_without_dovecot_keywords_is_dropped() {
        let mut flags = seen();
        flags.extend_keywords(["Work"]);
        let (out, asks) = add("abc", flags, &[("root/cur/abc:2,", FILE)]);
        out.unwrap();
        assert_eq!(renames(&asks), [("root/cur/abc:2,", "root/cur/abc:2,S")]);
        let id = asks
            .iter()
            .find(|ask| format!("{ask:?}").contains("dovecot"));
        assert!(id.is_none(), "{asks:?}");
    }
}
