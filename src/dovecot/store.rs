//! # Dovecot keywords store
//!
//! I/O-free coroutine writing the `dovecot-keywords` slot table at
//! the root of a Maildir.
//!
//! ## Example
//!
//! ```rust,no_run
//! # #[cfg(all(feature = "client", feature = "std"))]
//! # {
//! use std::collections::BTreeMap;
//!
//! use io_free::app;
//! use io_maildir::client::{MaildirRun, MaildirSession};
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
//!
//! let mut table = BTreeMap::new();
//! table.insert('a', "Important".to_string());
//! table.insert('b', "Personal".to_string());
//!
//! app.maildir_dovecot_store(&maildir, &table).unwrap();
//! # }
//! ```

use core::{error::Error, fmt, str};

use alloc::{collections::BTreeMap, string::String};

use io_free::io::Io;
use io_fs::{FsAsk, path::FsKind};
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
/// content is written under `tmp/`, flushed, then renamed over the file,
/// and the Maildir is flushed.
///
/// The temporary file gets a unique name, its inputs asked of the host
/// once the file is read (the wall clock, the process id and the host
/// name) with a process-wide counter. It is first created empty, only
/// when none is there, so a name another operation still writes under
/// fails the store with
/// [`FsError::AlreadyExists`](io_fs::FsError::AlreadyExists)
/// naming it; the content is then written into it. A `tmp/` gone since
/// the load is created again, once. A write, a flush or a rename failing
/// removes the temporary file, the keyword file left as it was.
pub async fn maildir_dovecot_store<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    table: &BTreeMap<char, String>,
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

    let unique = MaildirUnique::ask(io).await;
    let tmp = maildir.tmp().join(&mint_id(&unique, maildir.separator));
    tmp_file_create(io, &maildir.tmp(), &tmp).await?;
    tmp_file_write(io, &tmp, text.into_bytes()).await?;
    tmp_file_sync(io, &tmp).await?;
    tmp_replace(io, &tmp, &path).await?;
    dir_sync(io, maildir.path()).await?;

    debug!("stored dovecot keywords");
    Ok(())
}
