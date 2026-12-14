//! # Entry copy
//!
//! I/O-free coroutine copying a Maildir entry to another Maildir.
//!
//! Copying is a fresh delivery into `target`: a brand-new Maildir
//! unique name is minted (from a [`MaildirUnique`], like
//! [`maildir_entry_store`]) instead of reusing the source basename.
//! Reusing the source name would carry folder-specific metadata baked
//! into it by other tools, e.g. mbsync's `,U=<uid>` infix valid only in
//! the source folder, into the destination, corrupting its sync state
//! and risking a silent overwrite of a same-named entry. The source
//! flags are preserved.
//!
//! It is a delivery in the other sense too: the bytes are copied into
//! the target `/tmp` and renamed into place, as [`maildir_entry_store`]
//! writes them. Nothing is ever enumerated under its final name before
//! every byte is behind it, so a process dying mid-copy leaves at worst
//! a stray file in `/tmp` rather than a truncated message in `/cur`.
//!
//! [`maildir_entry_store`]: crate::entry::store::maildir_entry_store
//!
//! ## Example
//!
//! ```rust,no_run
//! # #[cfg(all(feature = "client", feature = "std"))]
//! # {
//! use io_free::app;
//! use io_maildir::{
//!     client::{MaildirRun, MaildirSession},
//!     entry::MaildirUnique,
//! };
//!
//! app! {
//!     fs: io_fs_std;
//! }
//!
//! let mut app = App::new(&());
//! let session = MaildirSession::new("/path/to/root");
//! let source = app.maildir_load(&session, "inbox").unwrap();
//! let target = app.maildir_load(&session, "archive").unwrap();
//!
//! let id = app
//!     .maildir_entry_copy(
//!         &session,
//!         "1700000000.1.M0P1.host",
//!         &source,
//!         &target,
//!         None,
//!         MaildirUnique::draw(),
//!     )
//!     .unwrap();
//!
//! println!("copied as {id}");
//! # }
//! ```

use core::{error::Error, fmt};

use alloc::string::String;

use io_free::io::Io;
use io_fs::{FsAsk, FsError};
use log::debug;

use crate::{
    coroutine::{
        MaildirFsError, MaildirIo, at, dir_sync, tmp_discard, tmp_file_create, tmp_file_sync,
        tmp_rename,
    },
    dovecot::{
        dovecot_allocate, load::MaildirDovecotLoadError, load::maildir_dovecot_load,
        store::MaildirDovecotStoreError,
    },
    entry::{
        MaildirUnique,
        locate::{MaildirEntryLocateError, MaildirEntryLocateOutput, maildir_entry_locate},
        mint_id,
    },
    flag::{MaildirFlags, has_keyword_letters},
    maildir::{Maildir, MaildirSubdir},
    options::MaildirOptions,
    path::MaildirFsPath,
};

/// Failure causes of [`maildir_entry_copy`].
#[derive(Clone, Debug)]
pub enum MaildirEntryCopyError {
    /// The source entry could not be located.
    Locate(MaildirEntryLocateError),
    /// The keyword file of the source could not be read.
    DovecotLoad(MaildirDovecotLoadError),
    /// The slots of the keywords could not be allocated in the target.
    DovecotStore(MaildirDovecotStoreError),
    /// A filesystem request of the delivery failed.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirEntryCopyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locate(err) => fmt::Display::fmt(err, f),
            Self::DovecotLoad(err) => fmt::Display::fmt(err, f),
            Self::DovecotStore(err) => fmt::Display::fmt(err, f),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirEntryCopyError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Locate(err) => err.source(),
            Self::DovecotLoad(err) => err.source(),
            Self::DovecotStore(err) => err.source(),
            Self::Fs(err) => err.source(),
        }
    }
}

impl From<MaildirEntryLocateError> for MaildirEntryCopyError {
    fn from(err: MaildirEntryLocateError) -> Self {
        Self::Locate(err)
    }
}

impl From<MaildirDovecotLoadError> for MaildirEntryCopyError {
    fn from(err: MaildirDovecotLoadError) -> Self {
        Self::DovecotLoad(err)
    }
}

impl From<MaildirDovecotStoreError> for MaildirEntryCopyError {
    fn from(err: MaildirDovecotStoreError) -> Self {
        Self::DovecotStore(err)
    }
}

impl From<MaildirFsError> for MaildirEntryCopyError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Copies the entry `id` of `source` into `target` under a name minted
/// from `unique`, returning the id the copy got; `None` target_subdir
/// keeps the source subdir.
///
/// The bytes are copied under the target's `tmp/`, flushed, renamed
/// into place, and the subdirectory is flushed. The source is left as it
/// is.
///
/// The copy replaces nothing: its file under `tmp/` is first created
/// empty, only when none is there (a `tmp/` gone since the load created
/// again, once), then the bytes copied over it, and a name taken in the
/// target subdirectory fails the copy with
/// [`FsError::AlreadyExists`] naming it, the file under `tmp/` removed.
/// The name is probed just before the rename, which narrows but does not
/// close the race with another process taking it. Each copy needs a
/// `unique` given to no other operation. A copy of the bytes, a flush or
/// a rename failing removes the file under `tmp/` too.
///
/// With [`MaildirOptions::dovecot_keywords`] set, the keyword letters of
/// a copy landing in `cur/` of another Maildir are renamed through the
/// target's own `dovecot-keywords` file, slots allocated there as a
/// store does, so every keyword keeps its meaning; a letter the source
/// file does not name is dropped, and a source file that cannot be read
/// fails the copy before anything lands. Otherwise the letters are
/// carried verbatim.
pub async fn maildir_entry_copy<V: MaildirIo>(
    io: Io<V>,
    id: &str,
    source: &Maildir,
    target: &Maildir,
    target_subdir: Option<MaildirSubdir>,
    options: &MaildirOptions,
    unique: &MaildirUnique,
) -> Result<String, MaildirEntryCopyError> {
    let located = maildir_entry_locate(io, source, id).await?;
    let subdir = target_subdir.unwrap_or(located.subdir.clone());
    let flags = transfer_flags::<_, MaildirEntryCopyError>(
        io, source, target, &subdir, &located, options, unique,
    );
    let flags = flags.await?;

    let id = mint_id(unique, target.separator);
    let tmp = target.tmp().join(&id);
    let path = target_path(target, &subdir, &id, &flags);

    tmp_file_create(io, &target.tmp(), &tmp).await?;

    let copied = io.file_copy(located.path.as_str(), tmp.as_str()).await;
    if let Err(err) = copied {
        if !matches!(err, FsError::Interrupted) {
            tmp_discard(io, &tmp).await?;
        }
        return Err(at(&located.path)(err).into());
    }

    tmp_file_sync(io, &tmp).await?;
    tmp_rename(io, &tmp, &path).await?;
    dir_sync(io, &target.subdir(&subdir)).await?;

    debug!("copied entry as {id}");
    Ok(id)
}

/// The flags an entry `located` in `source` lands with in `subdir` of
/// `target`, a copy or a move.
///
/// With [`MaildirOptions::dovecot_keywords`] set, the keyword letters of
/// an entry landing in `cur/` of another Maildir are renamed through the
/// target's own `dovecot-keywords` file, slots allocated there as a
/// store does (the file stored when it grows, its temporary file named
/// after `unique`), so every keyword keeps its meaning; a letter the
/// source file does not name is dropped. The source's file must be read
/// for it: read as empty, it would name none of the letters. An entry
/// carrying no keyword letter keeps its letters without reading it, as
/// does every entry when the option is unset, and one whose letters the
/// source file names none of drops them without reading the target's.
pub(crate) async fn transfer_flags<V: MaildirIo, E>(
    io: Io<V>,
    source: &Maildir,
    target: &Maildir,
    subdir: &MaildirSubdir,
    located: &MaildirEntryLocateOutput,
    options: &MaildirOptions,
    unique: &MaildirUnique,
) -> Result<MaildirFlags, E>
where
    E: From<MaildirDovecotLoadError> + From<MaildirDovecotStoreError>,
{
    let entry = source.entry(located.path.clone());

    let verbatim = !options.dovecot_keywords
        || source.path() == target.path()
        || *subdir != MaildirSubdir::Cur
        || !has_keyword_letters(&entry);

    if verbatim {
        return Ok(located.flags.clone());
    }

    let table = maildir_dovecot_load(io, source).await?;
    let keywords = MaildirFlags::with_dovecot(&entry, &table).drain_keywords();
    let mut flags: MaildirFlags = located.flags.iter().cloned().collect();

    if keywords.is_empty() {
        return Ok(flags);
    }

    let letters = dovecot_allocate(io, target, &keywords, unique).await?;
    flags.extend_letters(letters);
    Ok(flags)
}

/// The path an entry named `id` lands at in `subdir` of `target`, only
/// `cur/` carrying `flags`.
pub(crate) fn target_path(
    target: &Maildir,
    subdir: &MaildirSubdir,
    id: &str,
    flags: &MaildirFlags,
) -> MaildirFsPath {
    match subdir {
        MaildirSubdir::Cur => {
            let name = format!("{id}{}2,{flags}", target.separator);
            target.cur().join(&name)
        }
        MaildirSubdir::New => target.new().join(id),
        MaildirSubdir::Tmp => target.tmp().join(id),
    }
}
