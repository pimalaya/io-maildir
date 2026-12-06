//! I/O-free coroutine locating many Maildir entries from one read of
//! each subdirectory, where [`maildir_entry_locate`] reads them per ID.
//!
//! [`maildir_entry_locate`]: crate::entry::locate::maildir_entry_locate
//!
//! # Example
//!
//! ```rust,no_run
//! use io_maildir::client::{MaildirClient, MaildirClientStd};
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//! let maildir = client.maildir_load("inbox").unwrap();
//!
//! let ids = ["1700000000.1.M0P1.host", "1700000001.2.M0P1.host"];
//!
//! for (id, entry) in client.entry_locate_many(&maildir, &ids).unwrap() {
//!     println!("found {id} at {}", entry.path);
//! }
//! ```

use core::{error::Error, fmt};

use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::String,
};

use io_free::io::Io;
use log::debug;

use crate::{
    coroutine::{MaildirFsError, MaildirIo},
    entry::{
        MAX_DIR_READS,
        locate::{MaildirEntryLocateOutput, is_entry_name, read_subdirs, scan},
    },
    maildir::{Maildir, MaildirSubdir},
};

/// Failure causes of [`maildir_entry_locate_many`].
#[derive(Clone, Debug)]
pub enum MaildirEntryLocateManyError {
    /// A subdirectory could not be read.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirEntryLocateManyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirEntryLocateManyError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
        }
    }
}

impl From<MaildirFsError> for MaildirEntryLocateManyError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Locates the entries of `maildir` named by `ids`, exact logical IDs or
/// complete basenames, all from one read of `new/`, `tmp/` and `cur/`.
///
/// Each ID resolves to the entry
/// [`maildir_entry_locate`](crate::entry::locate::maildir_entry_locate)
/// would find; one that names no entry is left out of the output. The
/// subdirectories are read again while a matching name is reported
/// gone.
pub async fn maildir_entry_locate_many<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    ids: &[&str],
) -> Result<BTreeMap<String, MaildirEntryLocateOutput>, MaildirEntryLocateManyError> {
    let separator = maildir.separator;
    let ids = ids.iter().filter(|id| is_entry_name(id, separator));
    let ids: BTreeSet<String> = ids.map(|id| String::from(*id)).collect();
    let subdirs = [MaildirSubdir::New, MaildirSubdir::Tmp, MaildirSubdir::Cur];
    let mut reads = 1;

    loop {
        let entries = read_subdirs(io, maildir, &subdirs).await?;
        let (found, gone) = scan(maildir, &ids, entries);

        if gone && reads < MAX_DIR_READS {
            reads += 1;
            continue;
        }

        debug!("located {} of {} entries", found.len(), ids.len());
        return Ok(found);
    }
}

#[cfg(test)]
mod tests {
    use alloc::{string::ToString, vec::Vec};

    use io_free::fs::{Fs, FsKind};

    use crate::{
        coroutine::script::*,
        entry::{
            locate::{MaildirEntryLocateError, maildir_entry_locate},
            locate_many::*,
        },
        path::MaildirFsPath,
    };

    const IO: Io<Fs> = Io::new();
    const FILE: FsKind = FsKind::File;
    const MISSING: FsKind = FsKind::Missing;

    fn maildir() -> Maildir {
        Maildir::from_path("root")
    }

    /// Locates `ids` in a Maildir holding the next of `reads` each time
    /// its subdirectories are read again, returning what was found and
    /// the requests it took.
    fn locate(
        ids: &[&str],
        reads: &[&[(&str, FsKind)]],
    ) -> (BTreeMap<String, MaildirEntryLocateOutput>, usize) {
        let maildir = maildir();
        let run = tree(maildir_entry_locate_many(IO, &maildir, ids), reads);
        (run.output.unwrap(), run.asks.len())
    }

    /// Locates `id` alone with [`maildir_entry_locate`] in a Maildir
    /// holding `tree`.
    fn locate_one(id: &str, files: &[(&str, FsKind)]) -> Option<MaildirFsPath> {
        let maildir = maildir();
        match tree(maildir_entry_locate(IO, &maildir, id), &[files]).output {
            Ok(out) => Some(out.path),
            Err(MaildirEntryLocateError::NotFound(_)) => None,
            Err(err) => panic!("unexpected {err:?}"),
        }
    }

    #[test]
    fn any_number_of_ids_costs_one_read_of_each_subdirectory() {
        let tree = [
            ("root/new/a", FILE),
            ("root/cur/b:2,S", FILE),
            ("root/cur/c:2,FS", FILE),
            ("root/cur/d:2,", FILE),
        ];

        let (found, requests) = locate(&["a", "b", "c:2,FS", "missing"], &[&tree]);
        let paths: Vec<&str> = found.values().map(|out| out.path.as_str()).collect();

        assert_eq!(paths, ["root/new/a", "root/cur/b:2,S", "root/cur/c:2,FS"]);
        assert_eq!(found["b"].subdir, MaildirSubdir::Cur);
        assert_eq!(found["c:2,FS"].flags.to_string(), "FS");
        assert_eq!(requests, 3);
    }

    #[test]
    fn each_id_resolves_as_it_does_alone() {
        let tree = [
            ("root/new/a:2,F", FILE),
            ("root/cur/a", FILE),
            ("root/tmp/b", FILE),
            ("root/cur/b", FILE),
            ("root/tmp/c:2,S", FILE),
            ("root/new/d:2,S", FILE),
            ("root/new/d:2,F", FILE),
            ("root/cur/d:2,", FILE),
            ("root/cur/e:2,S", FsKind::Dir),
            ("root/cur/.f", FILE),
            ("root/cur/g1:2,S", FILE),
        ];
        let ids = ["a", "b", "c", "c:2,S", "d", "e", ".f", "g", "", "a/b"];

        let (found, _) = locate(&ids, &[&tree]);

        for id in ids {
            let alone = locate_one(id, &tree);
            let batched = found.get(id).map(|out| out.path.clone());
            assert_eq!(batched, alone, "{id:?}");
        }
    }

    #[test]
    fn a_match_gone_while_read_is_looked_for_again() {
        let first = [("root/cur/a:2,", MISSING), ("root/cur/b:2,S", FILE)];
        let second = [("root/cur/a:2,S", FILE), ("root/cur/b:2,S", FILE)];

        let (found, requests) = locate(&["a", "b"], &[&first, &second]);
        assert_eq!(found["a"].path, MaildirFsPath::from("root/cur/a:2,S"));
        assert_eq!(requests, 2 * 3);

        let (found, requests) = locate(&["a", "b"], &[&first]);
        assert!(!found.contains_key("a") && found.contains_key("b"));
        assert_eq!(requests, 3 * 3);
    }
}
