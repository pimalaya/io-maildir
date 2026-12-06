//! I/O-free coroutine listing entries (no body) in a Maildir.
//!
//! # Example
//!
//! ```rust,no_run
//! use io_maildir::client::{MaildirClient, MaildirClientStd};
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//! let maildir = client.maildir_load("inbox").unwrap();
//!
//! for entry in client.entry_list(&maildir).unwrap() {
//!     println!("{}", entry.path());
//! }
//! ```

use core::{error::Error, fmt};

use alloc::collections::BTreeSet;

use io_free::{fs::FsKind, io::Io};
use log::debug;

use crate::{
    coroutine::{MaildirFsError, MaildirIo},
    entry::{
        MAX_DIR_READS, MaildirEntry,
        locate::{is_gone, read_subdirs},
    },
    maildir::{Maildir, MaildirSubdir},
    path::MaildirFsPath,
};

/// Failure causes of [`maildir_entry_list`].
#[derive(Clone, Debug)]
pub enum MaildirEntryListError {
    /// Every read listed a name that was gone when its kind was read.
    Unstable(MaildirFsPath),
    /// A subdirectory could not be read.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirEntryListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unstable(path) => write!(
                f,
                "Maildir messages list failed: {path} kept changing while it was read"
            ),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirEntryListError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirFsError> for MaildirEntryListError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Lists every entry of `maildir` from one read of `new/` and one of
/// `cur/`; bodies are not read.
///
/// Only regular files are listed, dotfiles left out, from the kinds the
/// reads give: no request per entry. A name reported
/// [`FsKind::Missing`] was renamed or removed while the host read: the
/// subdirectories are read again rather than the entry left out, and
/// the listing fails if that keeps happening. A symbolic link to nothing
/// is no entry, and no reason to read again.
pub async fn maildir_entry_list<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
) -> Result<BTreeSet<MaildirEntry>, MaildirEntryListError> {
    let subdirs = [MaildirSubdir::New, MaildirSubdir::Cur];

    for _ in 0..MAX_DIR_READS {
        let mut found = BTreeSet::new();
        let mut gone = false;

        for (subdir, entries) in read_subdirs(io, maildir, &subdirs).await? {
            let dir = maildir.subdir(&subdir);

            for entry in entries {
                if entry.name.starts_with('.') {
                    continue;
                }

                if entry.kind == FsKind::File {
                    found.insert(maildir.entry(dir.join(&entry.name)));
                } else if is_gone(&entry) {
                    gone = true;
                }
            }
        }

        if !gone {
            debug!("listed {} entries", found.len());
            return Ok(found);
        }
    }

    Err(MaildirEntryListError::Unstable(maildir.path().clone()))
}

#[cfg(test)]
mod tests {
    use alloc::{
        string::{String, ToString},
        vec::Vec,
    };

    use io_free::fs::{Fs, FsDirEntry};

    use crate::{coroutine::script::*, entry::list::*};

    const IO: Io<Fs> = Io::new();
    const FILE: FsKind = FsKind::File;
    const MISSING: FsKind = FsKind::Missing;

    fn maildir() -> Maildir {
        Maildir::from_path("root")
    }

    /// Lists a Maildir holding the next of `reads` each time its
    /// subdirectories are read again, returning the paths listed and the
    /// requests it took.
    fn list(reads: &[&[(&str, FsKind)]]) -> (Result<Vec<String>, MaildirEntryListError>, usize) {
        let maildir = maildir();
        let run = tree(maildir_entry_list(IO, &maildir), reads);
        let paths = |entries: BTreeSet<MaildirEntry>| {
            let entries = entries.iter();
            entries.map(|entry| entry.path().to_string()).collect()
        };
        (run.output.map(paths), run.asks.len())
    }

    #[test]
    fn empty_maildir_returns_empty() {
        let (out, requests) = list(&[&[]]);
        assert!(out.unwrap().is_empty());
        assert_eq!(requests, 2);
    }

    #[test]
    fn a_listing_keeps_the_files_and_costs_one_read_of_each_subdirectory() {
        let tree = [
            ("root/new/a", FILE),
            ("root/cur/b:2,S", FILE),
            ("root/cur/.hidden", FILE),
            ("root/cur/folder", FsKind::Dir),
            ("root/cur/socket", FsKind::Other),
            ("root/tmp/c", FILE),
        ];

        let (out, requests) = list(&[&tree]);
        assert_eq!(out.unwrap(), ["root/cur/b:2,S", "root/new/a"]);
        assert_eq!(requests, 2);
    }

    #[test]
    fn an_entry_gone_while_read_is_listed_under_the_name_it_took() {
        let first = [("root/cur/a:2,", MISSING), ("root/cur/b:2,S", FILE)];
        let second = [("root/cur/a:2,S", FILE), ("root/cur/b:2,S", FILE)];

        let (out, requests) = list(&[&first, &second]);
        assert_eq!(out.unwrap(), ["root/cur/a:2,S", "root/cur/b:2,S"]);
        assert_eq!(requests, 2 * 2);
    }

    #[test]
    fn a_maildir_that_keeps_changing_is_an_error_not_a_short_listing() {
        let tree = [("root/cur/a:2,", MISSING), ("root/cur/b:2,S", FILE)];

        let (out, requests) = list(&[&tree]);
        out.unwrap_err();
        assert_eq!(requests, 3 * 2);
    }

    #[test]
    fn a_dangling_link_is_skipped_without_reading_again() {
        let maildir = maildir();
        let link = FsDirEntry {
            name: "a:2,S".into(),
            kind: MISSING,
            link: true,
        };
        let steps = [
            Ask::dir_read("root/new").then(entries(&[])),
            Ask::dir_read("root/cur").then(Reply::Entries(vec![link])),
        ];

        let found = script(maildir_entry_list(IO, &maildir), &steps).unwrap();
        assert!(found.is_empty());
    }
}
