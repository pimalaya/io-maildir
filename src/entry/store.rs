//! # Entry store
//!
//! I/O-free coroutine storing an entry in a Maildir per the
//! delivery protocol (write to `/tmp`, atomic rename into target).
//!
//! ## Example
//!
//! ```rust,no_run
//! # #[cfg(all(feature = "client", feature = "std"))]
//! # {
//! use io_free::app;
//! use io_maildir::{
//!     client::{MaildirRun, MaildirSession},
//!     entry::store::MaildirEntryStoreOutput,
//!     flag::MaildirFlags,
//!     maildir::MaildirSubdir,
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
//! let contents = b"From: alice@example.com\r\nSubject: Hello\r\n\r\nHello!\r\n".to_vec();
//!
//! let flags = MaildirFlags::default();
//! let subdir = MaildirSubdir::New;
//! let MaildirEntryStoreOutput { id, path } = app
//!     .maildir_entry_store(&session, &maildir, subdir, &flags, contents)
//!     .unwrap();
//!
//! println!("stored {id} at {path}");
//! # }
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

/// Stores `contents` as a new entry of `maildir` under `subdir` through
/// the tmp to cur/new rename dance: written under `tmp/`, flushed,
/// renamed into place, its subdirectory flushed.
///
/// The entry gets a unique name, its inputs asked of the host when the
/// entry is named, once its keywords have their slots (the wall clock,
/// the process id and the host name) with a process-wide counter.
///
/// The delivery replaces nothing: its file under `tmp/` is first created
/// empty, only when none is there (a `tmp/` gone since the load created
/// again, once), then the message written into it, its bytes handed to
/// the host without a copy, and a name taken in `subdir` fails the store
/// with
/// [`FsError::AlreadyExists`](io_fs::FsError::AlreadyExists)
/// naming it, the file under `tmp/` removed. The name is probed just
/// before the rename, which narrows but does not close the race with
/// another process taking it. A write, a flush or a rename failing
/// removes the file under `tmp/` too.
///
/// Its custom keywords are kept as `options` say: written in the
/// keyword header of the message, given the slot letters of the
/// `dovecot-keywords` file of `maildir` (slots allocated, the file
/// stored first when it grows, its temporary file given a unique name of
/// its own and renamed away before the entry is written), or dropped.
/// Only an entry stored in `cur/` carries flags in its name.
pub async fn maildir_entry_store<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    subdir: MaildirSubdir,
    flags: &MaildirFlags,
    contents: Vec<u8>,
    options: &MaildirOptions,
) -> Result<MaildirEntryStoreOutput, MaildirEntryStoreError> {
    let mut flags = flags.clone();
    let keywords = flags.drain_keywords();

    let contents = match options.keywords_header {
        Some(header) => inject_keywords(contents, header, &keywords),
        None => contents,
    };

    if options.dovecot_keywords && !keywords.is_empty() {
        let letters = dovecot_allocate(io, maildir, &keywords).await?;
        flags.extend_letters(letters);
    }

    let separator = maildir.separator;
    let id = mint_id(&MaildirUnique::ask(io).await, separator);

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
