//! I/O-free coroutine writing the `dovecot-keywords` slot table at
//! the root of a Maildir.
//!
//! # Example
//!
//! ```rust,no_run
//! use std::collections::BTreeMap;
//!
//! use io_maildir::client::{MaildirClient, MaildirClientStd};
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//! let maildir = client.maildir_load("inbox").unwrap();
//!
//! let mut table = BTreeMap::new();
//! table.insert('a', "Important".to_string());
//! table.insert('b', "Personal".to_string());
//!
//! client.dovecot_store(&maildir, &table).unwrap();
//! ```

use core::{error::Error, fmt, str};

use alloc::{collections::BTreeMap, string::String};

use io_free::{fs::FsKind, io::Io};
use log::debug;

use crate::{
    coroutine::{
        MaildirFsError, MaildirIo, at, dir_sync, is_kind, tmp_file_create, tmp_file_sync,
        tmp_file_write, tmp_replace,
    },
    dovecot::{FILENAME, load::MaildirDovecotLoadError, utils::rewrite_dovecot_keywords},
    entry::{MaildirUnique, mint_id},
    maildir::Maildir,
    path::MaildirFsPath,
};

/// Failure causes of [`maildir_dovecot_store`].
#[derive(Clone, Debug)]
pub enum MaildirDovecotStoreError {
    /// The file holds a line that is no keyword slot, or is not UTF-8.
    Malformed(MaildirFsPath),
    /// A filesystem request failed.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirDovecotStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(path) => write!(
                f,
                "Maildir dovecot store failed: {path} does not parse and is left as it is"
            ),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirDovecotStoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirFsError> for MaildirDovecotStoreError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

impl From<MaildirDovecotLoadError> for MaildirDovecotStoreError {
    fn from(err: MaildirDovecotLoadError) -> Self {
        match err {
            MaildirDovecotLoadError::Fs(err) => Self::Fs(err),
        }
    }
}

/// Persists the `dovecot-keywords` slot table at the root of a Maildir.
///
/// The file is read first, so the slots beyond `a..z` it holds are kept,
/// and one that does not parse is refused rather than replaced. The new
/// content is written under `tmp/`, named after `unique`, flushed, then
/// renamed over the file, and the Maildir is flushed.
///
/// The temporary file is first created empty, only when none is there,
/// so a `unique` given to another operation still writing fails the
/// store with
/// [`FsError::AlreadyExists`](io_free::fs::FsError::AlreadyExists)
/// naming it; the content is then written into it. A `tmp/` gone since
/// the load is created again, once. A write, a flush or a rename failing
/// removes the temporary file, the keyword file left as it was.
pub async fn maildir_dovecot_store<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    table: &BTreeMap<char, String>,
    unique: &MaildirUnique,
) -> Result<(), MaildirDovecotStoreError> {
    let path = maildir.path().join(FILENAME);

    let bytes = if is_kind(io, &path, FsKind::File).await? {
        io.file_read(path.as_str()).await.map_err(at(&path))?
    } else {
        Default::default()
    };

    let text = str::from_utf8(&bytes).ok();
    let Some(text) = text.and_then(|text| rewrite_dovecot_keywords(text, table)) else {
        return Err(MaildirDovecotStoreError::Malformed(path));
    };

    let tmp = maildir.tmp().join(&mint_id(unique, maildir.separator));
    tmp_file_create(io, &maildir.tmp(), &tmp).await?;
    tmp_file_write(io, &tmp, text.into_bytes()).await?;
    tmp_file_sync(io, &tmp).await?;
    tmp_replace(io, &tmp, &path).await?;
    dir_sync(io, maildir.path()).await?;

    debug!("stored dovecot keywords");
    Ok(())
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use io_free::fs::{Fs, FsError};

    use crate::{coroutine::script::*, dovecot::store::*};

    const IO: Io<Fs> = Io::new();

    fn maildir() -> Maildir {
        Maildir::from_path("root")
    }

    fn table(slots: &[(char, &str)]) -> BTreeMap<char, String> {
        let slots = slots.iter();
        slots
            .map(|(letter, name)| (*letter, String::from(*name)))
            .collect()
    }

    /// Stores `table` over a keyword file holding `file`, returning the
    /// filesystem steps asked for and the bytes written.
    fn store(
        table: &BTreeMap<char, String>,
        file: Option<&[u8]>,
    ) -> Result<(Vec<&'static str>, Vec<u8>), MaildirDovecotStoreError> {
        let keywords = "root/dovecot-keywords";
        let tmp = "root/tmp/1.#4M2P3.host";
        let mut steps = Vec::new();
        let mut written = Vec::new();

        let maildir = maildir();
        let unique = unique();
        let coroutine = maildir_dovecot_store(IO, &maildir, table, &unique);

        let run = host(coroutine, |ask| match ask {
            Ask::Meta(path) => {
                assert_eq!(path, keywords);
                steps.push("exists");
                match file {
                    Some(_) => Reply::Kind(FsKind::File),
                    None => Reply::Fail(FsError::NotFound),
                }
            }
            Ask::FileRead(path) => {
                assert_eq!(path, keywords);
                steps.push("read");
                Reply::Bytes(file.unwrap().into())
            }
            Ask::FileCreate(path) => {
                assert_eq!(path, tmp);
                steps.push("create");
                Reply::Done
            }
            Ask::FileWrite(path, bytes) => {
                assert_eq!(path, tmp);
                steps.push("write");
                written = bytes.clone();
                Reply::Done
            }
            Ask::FileSync(path) => {
                assert_eq!(path, tmp);
                steps.push("sync file");
                Reply::Done
            }
            Ask::Rename(from, to) => {
                assert_eq!((from.as_str(), to.as_str()), (tmp, keywords));
                steps.push("rename");
                Reply::Done
            }
            Ask::DirSync(path) => {
                assert_eq!(path, "root");
                steps.push("sync dir");
                Reply::Done
            }
            ask => panic!("unexpected {ask:?}"),
        });

        run.output.map(|()| (steps, written))
    }

    #[test]
    fn the_file_is_replaced_through_tmp_and_synced() {
        let table = table(&[('a', "$Junk"), ('b', "Work")]);
        let (steps, written) = store(&table, Some(b"0 $Junk\n")).unwrap();

        let expected = [
            "exists",
            "read",
            "create",
            "write",
            "sync file",
            "rename",
            "sync dir",
        ];
        assert_eq!(steps, expected);
        assert_eq!(written, b"0 $Junk\n1 Work\n");
    }

    #[test]
    fn a_missing_file_is_written_from_the_table() {
        let (steps, written) = store(&table(&[('a', "Project")]), None).unwrap();

        assert_eq!(
            steps,
            [
                "exists",
                "create",
                "write",
                "sync file",
                "rename",
                "sync dir"
            ]
        );
        assert_eq!(written, b"0 Project\n");
    }

    #[test]
    fn the_lines_beyond_the_letters_are_kept_in_place() {
        let table = table(&[('a', "$Junk"), ('c', "Work")]);
        let file = b"30 Far\n0 $Junk\n\n1 Dropped\n26 Beyond\n";
        let (_, written) = store(&table, Some(file)).unwrap();

        assert_eq!(written, b"30 Far\n0 $Junk\n26 Beyond\n2 Work\n");
    }

    #[test]
    fn a_file_that_does_not_parse_is_left_alone() {
        let table = table(&[('a', "$Junk"), ('b', "Work")]);
        let files: [&[u8]; 4] = [b"0 $Junk\nnot a slot\n", b"0 \xff\n", b"0\n", b"-1 x\n"];

        for file in files {
            let err = store(&table, Some(file)).unwrap_err();
            assert!(matches!(err, MaildirDovecotStoreError::Malformed(_)));
        }
    }

    #[test]
    fn a_tmp_gone_is_created_before_the_file_is_written() {
        let keywords = "root/dovecot-keywords";
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::meta(keywords).fail(FsError::NotFound),
            Ask::file_create(tmp).fail(FsError::NotFound),
            Ask::dir_create("root/tmp").done(),
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"0 Work\n").done(),
            Ask::file_sync(tmp).done(),
            Ask::rename(tmp, keywords).done(),
            Ask::dir_sync("root").done(),
        ];

        let maildir = maildir();
        let unique = unique();
        let table = table(&[('a', "Work")]);
        let coroutine = maildir_dovecot_store(IO, &maildir, &table, &unique);
        script(coroutine, &steps).unwrap();
    }

    /// Stores the keyword `Work` over no keyword file, answered `steps`
    /// once the file is found missing.
    fn store_work(steps: &[Step]) -> MaildirFsError {
        let mut all = vec![Ask::meta("root/dovecot-keywords").fail(FsError::NotFound)];
        all.extend_from_slice(steps);

        let maildir = maildir();
        let unique = unique();
        let table = table(&[('a', "Work")]);
        let coroutine = maildir_dovecot_store(IO, &maildir, &table, &unique);

        match script(coroutine, &all).unwrap_err() {
            MaildirDovecotStoreError::Fs(err) => err,
            err => panic!("expected a filesystem error, got {err:?}"),
        }
    }

    #[test]
    fn a_sync_failing_removes_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"0 Work\n").done(),
            Ask::file_sync(tmp).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).done(),
        ];

        let err = store_work(&steps);
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_rename_failing_removes_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"0 Work\n").done(),
            Ask::file_sync(tmp).done(),
            Ask::rename(tmp, "root/dovecot-keywords").fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).done(),
        ];

        let err = store_work(&steps);
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_tmp_file_that_cannot_be_removed_keeps_the_error_of_the_store() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let sync = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"0 Work\n").done(),
            Ask::file_sync(tmp).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).fail(FsError::failed(fmt::Error)),
        ];
        let rename = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"0 Work\n").done(),
            Ask::file_sync(tmp).done(),
            Ask::rename(tmp, "root/dovecot-keywords").fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).fail(FsError::failed(fmt::Error)),
        ];

        for steps in [&sync[..], &rename[..]] {
            let err = store_work(steps);
            assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
            assert_eq!(err.path.as_str(), tmp);
        }
    }

    #[test]
    fn an_interrupted_read_writes_nothing() {
        let maildir = maildir();
        let unique = unique();
        let table = table(&[('a', "Work")]);
        let steps = [Ask::meta("root/dovecot-keywords").fail(FsError::Interrupted)];

        let coroutine = maildir_dovecot_store(IO, &maildir, &table, &unique);
        let err = script(coroutine, &steps).unwrap_err();
        assert!(matches!(err, MaildirDovecotStoreError::Fs(err) if err.is_interrupted()));
    }
}
