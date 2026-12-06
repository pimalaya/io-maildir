//! I/O-free coroutine locating a Maildir entry by its ID.
//!
//! # Example
//!
//! ```rust,no_run
//! use io_maildir::{
//!     client::{MaildirClient, MaildirClientStd},
//!     entry::locate::MaildirEntryLocateOutput,
//! };
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//! let maildir = client.maildir_load("inbox").unwrap();
//!
//! let MaildirEntryLocateOutput { path, subdir, flags } = client
//!     .entry_locate(&maildir, "1700000000.1.M0P1.host")
//!     .unwrap();
//!
//! println!("found {path} in /{subdir} with flags `{flags}`");
//! ```

use core::{error::Error, fmt};

use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec::Vec,
};

use io_free::{
    fs::{FsDirEntry, FsKind},
    io::Io,
};
use log::{debug, trace};

use crate::{
    coroutine::{MaildirFsError, MaildirIo, dir_entries, is_kind},
    entry::{MAX_DIR_READS, is_reserved},
    flag::MaildirFlags,
    maildir::{Maildir, MaildirSubdir},
    path::MaildirFsPath,
};

/// Failure causes of [`maildir_entry_locate`].
#[derive(Clone, Debug)]
pub enum MaildirEntryLocateError {
    /// No entry with the given ID exists in the Maildir.
    NotFound(String),
    /// A subdirectory could not be read.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirEntryLocateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => {
                write!(f, "Maildir message locate failed: message {id} not found")
            }
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirEntryLocateError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirFsError> for MaildirEntryLocateError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Successful output of [`maildir_entry_locate`].
#[derive(Clone, Debug)]
pub struct MaildirEntryLocateOutput {
    /// The filesystem path of the located entry.
    pub path: MaildirFsPath,
    /// The subdir the entry was found in.
    pub subdir: MaildirSubdir,
    /// The flags parsed from the entry file name.
    pub flags: MaildirFlags,
}

/// Locates the entry of `maildir` named `id`, an exact logical ID or a
/// complete basename.
///
/// A complete basename is probed in `new/`, `tmp/` then `cur/`, one
/// request each until one is a regular file; on a miss `new/` and `cur/`
/// are read and matched by logical ID, and read again while a matching
/// name is reported gone. An `id` that can name no entry (empty, hidden,
/// holding a reserved character) is not found, before any request.
pub async fn maildir_entry_locate<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    id: &str,
) -> Result<MaildirEntryLocateOutput, MaildirEntryLocateError> {
    if !is_entry_name(id, maildir.separator) {
        return Err(MaildirEntryLocateError::NotFound(id.into()));
    }

    let exact = [
        (maildir.new(), MaildirSubdir::New),
        (maildir.tmp(), MaildirSubdir::Tmp),
        (maildir.cur(), MaildirSubdir::Cur),
    ];

    for (dir, subdir) in exact {
        let path = dir.join(id);

        if is_kind(io, &path, FsKind::File).await? {
            let entry = maildir.entry(path);
            let out = MaildirEntryLocateOutput {
                flags: entry.flags(),
                path: entry.into(),
                subdir,
            };
            debug!("located entry");
            trace!("path: {}", out.path);
            return Ok(out);
        }
    }

    let ids = BTreeSet::from([String::from(id)]);
    let subdirs = [MaildirSubdir::New, MaildirSubdir::Cur];

    for reads in 1..=MAX_DIR_READS {
        let entries = read_subdirs(io, maildir, &subdirs).await?;
        let (mut found, gone) = scan(maildir, &ids, entries);

        match found.remove(id) {
            Some(out) => {
                debug!("located entry");
                trace!("path: {}", out.path);
                return Ok(out);
            }
            None if gone && reads < MAX_DIR_READS => continue,
            None => break,
        }
    }

    Err(MaildirEntryLocateError::NotFound(id.into()))
}

/// Returns `true` when `id` can name an entry of a Maildir whose info
/// separator is `separator`: not empty, not hidden and holding no
/// reserved character.
pub(crate) fn is_entry_name(id: &str, separator: char) -> bool {
    let reserved = |c| is_reserved(c, separator);
    !id.is_empty() && !id.starts_with('.') && !id.contains(reserved)
}

/// The entries of each of `subdirs` of `maildir`, in order, a missing
/// one holding none.
pub(crate) async fn read_subdirs<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    subdirs: &[MaildirSubdir],
) -> Result<Vec<(MaildirSubdir, Vec<FsDirEntry>)>, MaildirFsError> {
    let mut read = Vec::with_capacity(subdirs.len());

    for subdir in subdirs {
        let entries = dir_entries(io, &maildir.subdir(subdir)).await?;
        read.push((subdir.clone(), entries));
    }

    Ok(read)
}

/// Whether an entry of a directory listing was gone when the host read
/// its kind: renamed or removed meanwhile. A symbolic link to nothing is
/// there, only dangling.
pub(crate) fn is_gone(entry: &FsDirEntry) -> bool {
    entry.kind == FsKind::Missing && !entry.link
}

/// Finds the best match of each of `ids` among the `entries` of the
/// subdirectories of `maildir`, and tells whether a matching name was
/// gone when its kind was read.
///
/// A complete name wins over a logical id, then `new/` over `tmp/` over
/// `cur/`, then the first path in order. `tmp/` matches by complete name
/// only, and only a regular file matches.
pub(crate) fn scan(
    maildir: &Maildir,
    ids: &BTreeSet<String>,
    entries: Vec<(MaildirSubdir, Vec<FsDirEntry>)>,
) -> (BTreeMap<String, MaildirEntryLocateOutput>, bool) {
    let mut best: BTreeMap<&String, (u8, MaildirFsPath, MaildirSubdir)> = BTreeMap::new();
    let mut gone = false;

    for (subdir, names) in entries {
        let rank = match subdir {
            MaildirSubdir::New => 0,
            MaildirSubdir::Tmp => 1,
            MaildirSubdir::Cur => 2,
        };
        let dir = maildir.subdir(&subdir);

        for entry in names {
            let name = entry.name.as_str();

            if name.starts_with('.') {
                continue;
            }

            let logical = match name.rsplit_once(maildir.separator) {
                Some((id, _)) if subdir != MaildirSubdir::Tmp => ids.get(id),
                _ => None,
            };
            let matches = [(ids.get(name), rank), (logical, rank + 3)];

            for (id, rank) in matches {
                let Some(id) = id else {
                    continue;
                };

                if is_gone(&entry) {
                    gone = true;
                }

                let path = dir.join(name);
                let held = best.get(id).map(|(rank, path, _)| (*rank, path));
                if entry.kind == FsKind::File && held.is_none_or(|held| (rank, &path) < held) {
                    best.insert(id, (rank, path, subdir.clone()));
                }
            }
        }
    }

    let found = best.into_iter().map(|(id, (_, path, subdir))| {
        let entry = maildir.entry(path);
        let out = MaildirEntryLocateOutput {
            flags: entry.flags(),
            path: entry.into(),
            subdir,
        };
        (id.clone(), out)
    });

    (found.collect(), gone)
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use io_free::fs::Fs;

    use crate::{coroutine::script::*, entry::locate::*, flag::MaildirFlag};

    const IO: Io<Fs> = Io::new();
    const FILE: FsKind = FsKind::File;
    const MISSING: FsKind = FsKind::Missing;

    fn maildir() -> Maildir {
        Maildir::from_path("root")
    }

    /// Locates `id` in a Maildir holding the next of `reads` each time
    /// its subdirectories are read again, returning the outcome and the
    /// requests it took.
    fn locate(
        id: &str,
        reads: &[&[(&str, FsKind)]],
    ) -> (
        Result<MaildirEntryLocateOutput, MaildirEntryLocateError>,
        Vec<Ask>,
    ) {
        let maildir = maildir();
        let run = tree(maildir_entry_locate(IO, &maildir, id), reads);
        (run.output, run.asks)
    }

    fn locate_error(id: &str, new: &[&str], cur: &[&str]) -> MaildirEntryLocateError {
        match locate_scanned_result(id, new, cur) {
            Err(err) => err,
            Ok(out) => panic!("expected NotFound, got {}", out.path),
        }
    }

    fn locate_scanned(id: &str, new: &[&str], cur: &[&str]) -> MaildirEntryLocateOutput {
        locate_scanned_result(id, new, cur)
            .unwrap_or_else(|err| panic!("expected entry, got {err:?}"))
    }

    fn locate_scanned_result(
        id: &str,
        new: &[&str],
        cur: &[&str],
    ) -> Result<MaildirEntryLocateOutput, MaildirEntryLocateError> {
        let paths = new.iter().chain(cur);
        let tree: Vec<(&str, FsKind)> = paths.map(|path| (*path, FILE)).collect();
        locate(id, &[&tree]).0
    }

    /// The requests probing `id` in new, tmp then cur.
    fn probes(id: &str) -> [Ask; 3] {
        ["new", "tmp", "cur"].map(|subdir| Ask::meta(&format!("root/{subdir}/{id}")))
    }

    #[test]
    fn found_in_new_returns_ok() {
        let (out, asks) = locate("abc", &[&[("root/new/abc", FILE)]]);
        let out = out.unwrap();
        assert_eq!(out.path, MaildirFsPath::from("root/new/abc"));
        assert_eq!(out.subdir, MaildirSubdir::New);
        assert_eq!(asks, [Ask::meta("root/new/abc")]);
    }

    #[test]
    fn not_found_returns_error() {
        let (out, asks) = locate("abc", &[&[]]);
        assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
        assert!(asks.contains(&Ask::dir_read("root/new")));
        assert!(asks.contains(&Ask::dir_read("root/cur")));
    }

    #[test]
    fn suffixed_new_is_found_by_logical_id_with_flags() {
        let out = locate_scanned("abc,U=5", &["root/new/abc,U=5:2,F"], &[]);
        assert_eq!(out.path, MaildirFsPath::from("root/new/abc,U=5:2,F"));
        assert_eq!(out.subdir, MaildirSubdir::New);
        assert!(out.flags.contains(&MaildirFlag::Flagged));
    }

    #[test]
    fn prefix_cur_candidate_is_not_a_match() {
        assert!(matches!(
            locate_error("abc", &[], &["root/cur/abc123:2,S"]),
            MaildirEntryLocateError::NotFound(_)
        ));
        assert!(matches!(
            locate_error("1", &[], &["root/cur/123:2,S"]),
            MaildirEntryLocateError::NotFound(_)
        ));
    }

    #[test]
    fn exact_complete_basename_and_stale_suffix_are_handled_exactly() {
        let out = locate_scanned("abc:2,S", &[], &["root/cur/abc:2,S"]);
        assert_eq!(out.path, MaildirFsPath::from("root/cur/abc:2,S"));
        assert_eq!(out.subdir, MaildirSubdir::Cur);
        assert!(out.flags.contains(&MaildirFlag::Seen));
        assert!(matches!(
            locate_error("abc:2,F", &[], &["root/cur/abc:2,S"]),
            MaildirEntryLocateError::NotFound(_)
        ));
    }

    #[test]
    fn scan_priority_is_new_then_cur_then_lexicographic() {
        let out = locate_scanned(
            "abc",
            &["root/new/abc:2,F", "root/new/abc:2,S"],
            &["root/cur/abc:2,S"],
        );
        assert_eq!(out.path, MaildirFsPath::from("root/new/abc:2,F"));
        assert_eq!(out.subdir, MaildirSubdir::New);
    }

    #[test]
    fn exact_tmp_flags_are_parsed_and_suffixed_tmp_is_not_scanned() {
        let (out, asks) = locate("abc:2,F", &[&[("root/tmp/abc:2,F", FILE)]]);
        let out = out.unwrap();
        assert_eq!(asks, probes("abc:2,F")[..2]);
        assert_eq!(out.subdir, MaildirSubdir::Tmp);
        assert!(out.flags.contains(&MaildirFlag::Flagged));

        let (out, _) = locate("abc", &[&[("root/tmp/abc:2,F", FILE)]]);
        assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
    }

    #[test]
    fn invalid_inputs_fail_before_yielding() {
        for id in ["", ".hidden", "a/b", "a\0b"] {
            let maildir = maildir();
            let out = script(maildir_entry_locate(IO, &maildir, id), &[]);
            assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
        }

        let mut maildir = maildir();
        maildir.separator = ';';

        for id in ["a\\b", "a:b"] {
            let out = script(maildir_entry_locate(IO, &maildir, id), &[]);
            assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
        }
    }

    #[test]
    fn a_backslash_is_a_valid_basename_on_the_colon() {
        let (out, _) = locate("a\\b", &[&[("root/new/a\\b", FILE)]]);
        let out = out.unwrap();
        assert_eq!(out.path, MaildirFsPath::from("root/new/a\\b"));
        assert_eq!(out.subdir, MaildirSubdir::New);
    }

    #[test]
    fn candidates_that_are_no_files_are_skipped() {
        let tree = [
            ("root/cur/abc:2,F", FsKind::Dir),
            ("root/cur/abc:2,R", FsKind::Other),
            ("root/cur/abc:2,S", FILE),
        ];
        let (out, _) = locate("abc", &[&tree]);
        assert_eq!(out.unwrap().path, MaildirFsPath::from("root/cur/abc:2,S"));

        let (out, _) = locate("abc", &[&tree[..2]]);
        assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
    }

    #[test]
    fn a_candidate_gone_while_read_is_located_under_the_name_it_took() {
        let first = [("root/cur/abc:2,", MISSING)];
        let second = [("root/cur/abc:2,S", FILE)];

        let (out, asks) = locate("abc", &[&first, &second]);
        assert_eq!(out.unwrap().path, MaildirFsPath::from("root/cur/abc:2,S"));

        let reads = [Ask::dir_read("root/new"), Ask::dir_read("root/cur")];
        let expected = [&probes("abc")[..], &reads, &reads].concat();
        assert_eq!(asks, expected);
    }

    #[test]
    fn a_candidate_that_stays_gone_is_not_found() {
        let (out, asks) = locate("abc", &[&[("root/cur/abc:2,", MISSING)]]);
        assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
        assert_eq!(asks.len(), 3 + 3 * 2);
    }

    #[test]
    fn a_complete_basename_costs_no_directory_read() {
        let tree = [("root/cur/abc:2,S", FILE), ("root/cur/abd:2,S", FILE)];

        let (out, asks) = locate("abc:2,S", &[&tree]);
        assert_eq!(out.unwrap().subdir, MaildirSubdir::Cur);
        assert_eq!(asks, probes("abc:2,S"));

        let (out, asks) = locate("abc", &[&tree]);
        assert_eq!(out.unwrap().path, MaildirFsPath::from("root/cur/abc:2,S"));
        let reads = [Ask::dir_read("root/new"), Ask::dir_read("root/cur")];
        assert_eq!(asks, [&probes("abc")[..], &reads].concat());
    }

    #[test]
    fn an_exact_name_wins_over_a_scanned_one() {
        let tree = [
            ("root/cur/abc", FILE),
            ("root/new/abc:2,F", FILE),
            ("root/tmp/abd", FILE),
            ("root/cur/abd", FILE),
        ];

        let (out, _) = locate("abc", &[&tree]);
        assert_eq!(out.unwrap().path, MaildirFsPath::from("root/cur/abc"));
        let (out, _) = locate("abd", &[&tree]);
        assert_eq!(out.unwrap().subdir, MaildirSubdir::Tmp);
    }

    #[test]
    fn a_dangling_link_is_no_entry_gone() {
        let maildir = maildir();
        let link = FsDirEntry {
            name: "abc:2,S".into(),
            kind: MISSING,
            link: true,
        };
        let mut steps: Vec<Step> = probes("abc")
            .map(|ask| ask.fail(io_free::fs::FsError::NotFound))
            .into();
        steps.push(Ask::dir_read("root/new").then(entries(&[])));
        steps.push(Ask::dir_read("root/cur").then(Reply::Entries(vec![link])));

        let out = script(maildir_entry_locate(IO, &maildir, "abc"), &steps);
        assert!(matches!(out, Err(MaildirEntryLocateError::NotFound(_))));
    }
}
