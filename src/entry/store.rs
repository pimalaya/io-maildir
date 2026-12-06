//! I/O-free coroutine storing an entry in a Maildir per the
//! delivery protocol (write to `/tmp`, atomic rename into target).
//!
//! # Example
//!
//! ```rust,no_run
//! use io_maildir::{
//!     client::{MaildirClient, MaildirClientStd},
//!     entry::store::MaildirEntryStoreOutput,
//!     flag::MaildirFlags,
//!     maildir::MaildirSubdir,
//! };
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//! let maildir = client.maildir_load("inbox").unwrap();
//! let contents = b"From: alice@example.com\r\nSubject: Hello\r\n\r\nHello!\r\n".to_vec();
//!
//! let flags = MaildirFlags::default();
//! let MaildirEntryStoreOutput { id, path } = client
//!     .entry_store(&maildir, MaildirSubdir::New, &flags, contents)
//!     .unwrap();
//!
//! println!("stored {id} at {path}");
//! ```

use core::{error::Error, fmt};

use alloc::{
    string::{String, ToString},
    vec::Vec,
};

use io_free::io::Io;
use log::{debug, trace};

use crate::{
    coroutine::{
        MaildirFsError, MaildirIo, dir_sync, tmp_file_create, tmp_file_sync, tmp_file_write,
        tmp_rename,
    },
    dovecot::{dovecot_allocate, store::MaildirDovecotStoreError},
    entry::{MaildirUnique, headers::inject_keywords, mint_id},
    flag::MaildirFlags,
    maildir::{Maildir, MaildirSubdir},
    options::MaildirOptions,
    path::MaildirFsPath,
};

/// Failure causes of [`maildir_entry_store`].
#[derive(Clone, Debug)]
pub enum MaildirEntryStoreError {
    /// The slots of the keywords could not be allocated.
    Dovecot(MaildirDovecotStoreError),
    /// A filesystem request of the delivery failed.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirEntryStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Dovecot(err) => fmt::Display::fmt(err, f),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirEntryStoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Dovecot(err) => err.source(),
            Self::Fs(err) => err.source(),
        }
    }
}

impl From<MaildirDovecotStoreError> for MaildirEntryStoreError {
    fn from(err: MaildirDovecotStoreError) -> Self {
        Self::Dovecot(err)
    }
}

impl From<MaildirFsError> for MaildirEntryStoreError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Successful output of [`maildir_entry_store`].
#[derive(Clone, Debug)]
pub struct MaildirEntryStoreOutput {
    /// The unique ID assigned to the stored entry.
    pub id: String,
    /// The final filesystem path of the stored entry.
    pub path: MaildirFsPath,
}

/// Stores `contents` as a new entry of `maildir` under `subdir`, named
/// after `unique`, through the tmp to cur/new rename dance: written
/// under `tmp/`, flushed, renamed into place, its subdirectory flushed.
///
/// The delivery replaces nothing: its file under `tmp/` is first created
/// empty, only when none is there (a `tmp/` gone since the load created
/// again, once), then the message written into it, its bytes handed to
/// the host without a copy, and a name taken in `subdir` fails the store
/// with
/// [`FsError::AlreadyExists`](io_free::fs::FsError::AlreadyExists)
/// naming it, the file under `tmp/` removed. The name is probed just
/// before the rename, which narrows but does not close the race with
/// another process taking it. Each store needs a `unique` given to no
/// other operation. A write, a flush or a rename failing removes the
/// file under `tmp/` too.
///
/// Its custom keywords are kept as `options` say: written in the
/// keyword header of the message, given the slot letters of the
/// `dovecot-keywords` file of `maildir` (slots allocated, the file
/// stored first when it grows, its temporary file named after `unique`
/// too and renamed away before the entry is written), or dropped. Only
/// an entry stored in `cur/` carries flags in its name.
pub async fn maildir_entry_store<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    subdir: MaildirSubdir,
    flags: &MaildirFlags,
    contents: Vec<u8>,
    options: &MaildirOptions,
    unique: &MaildirUnique,
) -> Result<MaildirEntryStoreOutput, MaildirEntryStoreError> {
    let mut flags = flags.clone();
    let keywords = flags.drain_keywords();

    let contents = match options.keywords_header {
        Some(header) => inject_keywords(contents, header, &keywords),
        None => contents,
    };

    if options.dovecot_keywords && !keywords.is_empty() {
        let letters = dovecot_allocate(io, maildir, &keywords, unique).await?;
        flags.extend_letters(letters);
    }

    let separator = maildir.separator;
    let id = mint_id(unique, separator);

    let mut name = id.clone();
    if subdir == MaildirSubdir::Cur {
        name.push(separator);
        name.push_str("2,");
        name.push_str(&flags.to_string());
    }

    let dir = maildir.subdir(&subdir);
    let tmp = maildir.tmp().join(&id);
    let path = dir.join(&name);

    tmp_file_create(io, &maildir.tmp(), &tmp).await?;
    tmp_file_write(io, &tmp, contents).await?;
    tmp_file_sync(io, &tmp).await?;
    tmp_rename(io, &tmp, &path).await?;
    dir_sync(io, &dir).await?;

    debug!("stored entry {id}");
    trace!("path: {path}");
    Ok(MaildirEntryStoreOutput { id, path })
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use io_free::fs::{Fs, FsError, FsKind};

    use crate::{coroutine::script::*, entry::store::*, flag::MaildirFlag};

    const IO: Io<Fs> = Io::new();

    fn maildir() -> Maildir {
        Maildir::from_path("root")
    }

    #[test]
    fn full_flow_returns_ok() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta("root/new/1.#4M2P3.host").fail(FsError::NotFound),
            Ask::rename(tmp, "root/new/1.#4M2P3.host").done(),
            Ask::dir_sync("root/new").done(),
        ];

        let maildir = maildir();
        let flags = MaildirFlags::default();
        let options = MaildirOptions::default();
        let unique = unique();
        let subdir = MaildirSubdir::New;
        let contents = b"hello".to_vec();
        let coroutine =
            maildir_entry_store(IO, &maildir, subdir, &flags, contents, &options, &unique);

        let out = script(coroutine, &steps).unwrap();
        assert!(out.id.starts_with("1."));
        assert!(out.path.as_str().contains("/new/"));
    }

    /// Stores `hello` into `new/` of the root Maildir, answered `steps`.
    fn store_new(steps: &[Step]) -> Result<MaildirEntryStoreOutput, MaildirEntryStoreError> {
        let maildir = maildir();
        let flags = MaildirFlags::default();
        let options = MaildirOptions::default();
        let unique = unique();
        let subdir = MaildirSubdir::New;
        let contents = b"hello".to_vec();
        let coroutine =
            maildir_entry_store(IO, &maildir, subdir, &flags, contents, &options, &unique);

        script(coroutine, steps)
    }

    #[test]
    fn a_name_taken_fails_the_delivery_and_removes_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let path = "root/new/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta(path).then(Reply::Kind(FsKind::File)),
            Ask::file_remove(tmp).done(),
        ];

        let MaildirEntryStoreError::Fs(err) = store_new(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::AlreadyExists), "{err:?}");
        assert_eq!(err.path.as_str(), path);
    }

    #[test]
    fn a_tmp_file_already_there_fails_the_delivery_naming_it() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [Ask::file_create(tmp).fail(FsError::AlreadyExists)];

        let MaildirEntryStoreError::Fs(err) = store_new(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::AlreadyExists), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_tmp_gone_is_created_and_the_write_asked_again() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let path = "root/new/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).fail(FsError::NotFound),
            Ask::dir_create("root/tmp").done(),
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta(path).fail(FsError::NotFound),
            Ask::rename(tmp, path).done(),
            Ask::dir_sync("root/new").done(),
        ];

        assert_eq!(store_new(&steps).unwrap().path.as_str(), path);
    }

    #[test]
    fn the_message_reaches_the_host_without_a_copy() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let path = "root/new/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).fail(FsError::NotFound),
            Ask::dir_create("root/tmp").done(),
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, &[b'x'; 4096]).done(),
            Ask::file_sync(tmp).done(),
            Ask::meta(path).fail(FsError::NotFound),
            Ask::rename(tmp, path).done(),
            Ask::dir_sync("root/new").done(),
        ];

        let maildir = maildir();
        let flags = MaildirFlags::default();
        let options = MaildirOptions::default();
        let unique = unique();
        let subdir = MaildirSubdir::New;
        let contents = alloc::vec![b'x'; 4096];
        let given = contents.as_ptr();
        let coroutine =
            maildir_entry_store(IO, &maildir, subdir, &flags, contents, &options, &unique);

        let out = run(coroutine, &steps);
        out.output.unwrap();
        let handed = out.asks.iter().find_map(|ask| match ask {
            Ask::FileWrite(_, bytes) => Some(bytes.as_ptr()),
            _ => None,
        });
        assert_eq!(handed, Some(given), "the bytes were copied");
    }

    #[test]
    fn a_write_failing_removes_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).done(),
        ];

        let MaildirEntryStoreError::Fs(err) = store_new(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_sync_failing_removes_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).done(),
        ];

        let MaildirEntryStoreError::Fs(err) = store_new(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_rename_failing_removes_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let path = "root/new/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta(path).fail(FsError::NotFound),
            Ask::rename(tmp, path).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).done(),
        ];

        let MaildirEntryStoreError::Fs(err) = store_new(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_tmp_file_that_cannot_be_removed_keeps_the_error_of_the_delivery() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let path = "root/new/1.#4M2P3.host";
        let sync = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).fail(FsError::failed(fmt::Error)),
        ];
        let rename = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta(path).fail(FsError::NotFound),
            Ask::rename(tmp, path).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).fail(FsError::failed(fmt::Error)),
        ];

        for steps in [&sync[..], &rename[..]] {
            let MaildirEntryStoreError::Fs(err) = store_new(steps).unwrap_err() else {
                panic!("expected a filesystem error");
            };
            assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
            assert_eq!(err.path.as_str(), tmp);
        }
    }

    #[test]
    fn an_interrupted_sync_or_rename_leaves_the_tmp_file() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let path = "root/new/1.#4M2P3.host";
        let sync = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).fail(FsError::Interrupted),
        ];
        let rename = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta(path).fail(FsError::NotFound),
            Ask::rename(tmp, path).fail(FsError::Interrupted),
        ];

        for steps in [&sync[..], &rename[..]] {
            let MaildirEntryStoreError::Fs(err) = store_new(steps).unwrap_err() else {
                panic!("expected a filesystem error");
            };
            assert!(err.is_interrupted(), "{err:?}");
        }
    }

    #[test]
    fn an_interrupted_removal_of_the_tmp_file_interrupts_the_delivery() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).fail(FsError::PermissionDenied),
            Ask::file_remove(tmp).fail(FsError::Interrupted),
        ];

        let MaildirEntryStoreError::Fs(err) = store_new(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(err.is_interrupted(), "{err:?}");
    }

    #[test]
    fn a_delivery_into_tmp_renames_its_file_onto_itself() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::rename(tmp, tmp).done(),
            Ask::dir_sync("root/tmp").done(),
        ];

        let maildir = maildir();
        let flags = MaildirFlags::default();
        let options = MaildirOptions::default();
        let unique = unique();
        let subdir = MaildirSubdir::Tmp;
        let contents = b"hello".to_vec();
        let coroutine =
            maildir_entry_store(IO, &maildir, subdir, &flags, contents, &options, &unique);

        assert_eq!(script(coroutine, &steps).unwrap().path.as_str(), tmp);
    }

    /// Stores a seen entry in `maildir` from the host `hostname`, every
    /// other input fixed, returning the name it was given.
    fn store(maildir: Maildir, hostname: &str) -> String {
        let seen = MaildirFlags::from_iter([MaildirFlag::Seen]);
        let options = MaildirOptions::default();
        let mut unique = unique();
        unique.hostname = hostname.into();
        let subdir = MaildirSubdir::Cur;
        let coroutine =
            maildir_entry_store(IO, &maildir, subdir, &seen, Vec::new(), &options, &unique);

        let run = tree(coroutine, &[&[]]);
        let out = run.output.unwrap();
        out.path.file_name().unwrap().to_string()
    }

    #[test]
    fn the_name_is_made_of_the_answers_alone() {
        assert_eq!(store(maildir(), "host"), "1.#4M2P3.host:2,S");
        assert_eq!(store(maildir(), "host"), "1.#4M2P3.host:2,S");
    }

    #[test]
    fn the_name_takes_the_separator_of_its_maildir() {
        let mut maildir = maildir();
        maildir.separator = ';';

        assert_eq!(store(maildir, "host"), "1.#4M2P3.host;2,S");
    }

    #[test]
    fn a_hostname_adds_no_path_segment_nor_info_section_to_the_name() {
        let name = store(maildir(), "mail/host:25\0x");
        assert_eq!(name, "1.#4M2P3.mail\\057host\\07225\\000x:2,S");

        let mut maildir = maildir();
        maildir.separator = ';';

        let name = store(maildir, "mail/host:25\0x;y\\z");
        assert_eq!(name, "1.#4M2P3.mail_host_25_x_y_z;2,S");
    }

    #[test]
    fn a_keyword_file_and_its_entry_share_a_name_in_turn() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let keywords = "root/dovecot-keywords";
        let steps = [
            Ask::meta(keywords).fail(FsError::NotFound),
            Ask::meta(keywords).fail(FsError::NotFound),
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"0 Work\n").done(),
            Ask::file_sync(tmp).done(),
            Ask::rename(tmp, keywords).done(),
            Ask::dir_sync("root").done(),
            Ask::file_create(tmp).done(),
            Ask::file_write(tmp, b"hello").done(),
            Ask::file_sync(tmp).done(),
            Ask::meta("root/cur/1.#4M2P3.host:2,Sa").fail(FsError::NotFound),
            Ask::rename(tmp, "root/cur/1.#4M2P3.host:2,Sa").done(),
            Ask::dir_sync("root/cur").done(),
        ];

        let maildir = maildir();
        let mut flags = MaildirFlags::from_iter([MaildirFlag::Seen]);
        flags.extend_keywords(["Work"]);
        let options = MaildirOptions {
            dovecot_keywords: true,
            ..Default::default()
        };
        let unique = unique();
        let subdir = MaildirSubdir::Cur;
        let contents = b"hello".to_vec();
        let coroutine =
            maildir_entry_store(IO, &maildir, subdir, &flags, contents, &options, &unique);

        script(coroutine, &steps).unwrap();
    }

    #[test]
    fn a_maildir_without_tmp_fails_the_delivery_naming_the_path() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).fail(FsError::NotFound),
            Ask::dir_create("root/tmp").done(),
            Ask::file_create(tmp).fail(FsError::NotFound),
        ];

        let err = store_new(&steps).unwrap_err();
        let MaildirEntryStoreError::Fs(err) = err else {
            panic!("expected a filesystem error, got {err:?}");
        };
        assert!(matches!(err.err, FsError::NotFound), "{err:?}");
        assert_eq!(err.path.as_str(), tmp);
    }

    #[test]
    fn a_tmp_that_cannot_be_made_fails_the_delivery_naming_it() {
        let tmp = "root/tmp/1.#4M2P3.host";
        let steps = [
            Ask::file_create(tmp).fail(FsError::NotFound),
            Ask::dir_create("root/tmp").fail(FsError::PermissionDenied),
        ];

        let err = store_new(&steps).unwrap_err();
        let MaildirEntryStoreError::Fs(err) = err else {
            panic!("expected a filesystem error, got {err:?}");
        };
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), "root/tmp");
    }
}
