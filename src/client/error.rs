//! # Maildir client error
//!
//! [`MaildirClientError`], the error of every client surface: the failed
//! coroutine, or the implementation's own means of answering requests.

use core::{error::Error, fmt};

use alloc::boxed::Box;

use crate::{
    coroutine::MaildirFsError,
    dovecot::{load::MaildirDovecotLoadError, store::MaildirDovecotStoreError},
    entry::{
        copy::MaildirEntryCopyError, delete::MaildirEntryDeleteError, get::MaildirEntryGetError,
        list::MaildirEntryListError, locate::MaildirEntryLocateError,
        locate_many::MaildirEntryLocateManyError, r#move::MaildirEntryMoveError,
        read::MaildirEntryReadError, store::MaildirEntryStoreError,
    },
    flag::{add::MaildirFlagsAddError, remove::MaildirFlagsRemoveError, set::MaildirFlagsSetError},
    maildir::{
        create::MaildirCreateError, delete::MaildirDeleteError, list::MaildirListError,
        load::MaildirLoadError, rename::MaildirRenameError,
    },
};

/// Errors returned by the [`MaildirClient`] and [`MaildirClientAsync`]
/// operations.
///
/// [`MaildirClient`]: crate::client::MaildirClient
/// [`MaildirClientAsync`]: crate::client::MaildirClientAsync
#[derive(Debug)]
pub enum MaildirClientError {
    /// The dovecot-keywords load coroutine failed.
    DovecotLoad(MaildirDovecotLoadError),
    /// The dovecot-keywords store coroutine failed.
    DovecotStore(MaildirDovecotStoreError),
    /// The flags-add coroutine failed.
    FlagsAdd(MaildirFlagsAddError),
    /// The flags-remove coroutine failed.
    FlagsRemove(MaildirFlagsRemoveError),
    /// The flags-set coroutine failed.
    FlagsSet(MaildirFlagsSetError),
    /// The Maildir-create coroutine failed.
    MaildirCreate(MaildirCreateError),
    /// The Maildir-delete coroutine failed.
    MaildirDelete(MaildirDeleteError),
    /// The Maildir-list coroutine failed.
    MaildirList(MaildirListError),
    /// The Maildir-load coroutine failed.
    MaildirLoad(MaildirLoadError),
    /// The Maildir-rename coroutine failed.
    MaildirRename(MaildirRenameError),
    /// The entry-copy coroutine failed.
    EntryCopy(MaildirEntryCopyError),
    /// The entry-delete coroutine failed.
    EntryDelete(MaildirEntryDeleteError),
    /// The entry-get coroutine failed.
    EntryGet(MaildirEntryGetError),
    /// The entry-list coroutine failed.
    EntryList(MaildirEntryListError),
    /// The entry-locate coroutine failed.
    EntryLocate(MaildirEntryLocateError),
    /// The entry-locate-many coroutine failed.
    EntryLocateMany(MaildirEntryLocateManyError),
    /// The entry-move coroutine failed.
    EntryMove(MaildirEntryMoveError),
    /// An entry-read coroutine failed.
    EntryRead(MaildirEntryReadError),
    /// The entry-store coroutine failed.
    EntryStore(MaildirEntryStoreError),
    /// A coroutine of the caller's own failed on a filesystem request.
    Fs(MaildirFsError),
    /// The implementation's own means of answering requests failed.
    Transport(Box<dyn Error + Send + Sync>),
}

impl fmt::Display for MaildirClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DovecotLoad(err) => fmt::Display::fmt(err, f),
            Self::DovecotStore(err) => fmt::Display::fmt(err, f),
            Self::FlagsAdd(err) => fmt::Display::fmt(err, f),
            Self::FlagsRemove(err) => fmt::Display::fmt(err, f),
            Self::FlagsSet(err) => fmt::Display::fmt(err, f),
            Self::MaildirCreate(err) => fmt::Display::fmt(err, f),
            Self::MaildirDelete(err) => fmt::Display::fmt(err, f),
            Self::MaildirList(err) => fmt::Display::fmt(err, f),
            Self::MaildirLoad(err) => fmt::Display::fmt(err, f),
            Self::MaildirRename(err) => fmt::Display::fmt(err, f),
            Self::EntryCopy(err) => fmt::Display::fmt(err, f),
            Self::EntryDelete(err) => fmt::Display::fmt(err, f),
            Self::EntryGet(err) => fmt::Display::fmt(err, f),
            Self::EntryList(err) => fmt::Display::fmt(err, f),
            Self::EntryLocate(err) => fmt::Display::fmt(err, f),
            Self::EntryLocateMany(err) => fmt::Display::fmt(err, f),
            Self::EntryMove(err) => fmt::Display::fmt(err, f),
            Self::EntryRead(err) => fmt::Display::fmt(err, f),
            Self::EntryStore(err) => fmt::Display::fmt(err, f),
            Self::Fs(err) => fmt::Display::fmt(err, f),
            Self::Transport(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirClientError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::DovecotLoad(err) => err.source(),
            Self::DovecotStore(err) => err.source(),
            Self::FlagsAdd(err) => err.source(),
            Self::FlagsRemove(err) => err.source(),
            Self::FlagsSet(err) => err.source(),
            Self::MaildirCreate(err) => err.source(),
            Self::MaildirDelete(err) => err.source(),
            Self::MaildirList(err) => err.source(),
            Self::MaildirLoad(err) => err.source(),
            Self::MaildirRename(err) => err.source(),
            Self::EntryCopy(err) => err.source(),
            Self::EntryDelete(err) => err.source(),
            Self::EntryGet(err) => err.source(),
            Self::EntryList(err) => err.source(),
            Self::EntryLocate(err) => err.source(),
            Self::EntryLocateMany(err) => err.source(),
            Self::EntryMove(err) => err.source(),
            Self::EntryRead(err) => err.source(),
            Self::EntryStore(err) => err.source(),
            Self::Fs(err) => err.source(),
            Self::Transport(err) => err.source(),
        }
    }
}

impl From<MaildirDovecotLoadError> for MaildirClientError {
    fn from(err: MaildirDovecotLoadError) -> Self {
        Self::DovecotLoad(err)
    }
}

impl From<MaildirDovecotStoreError> for MaildirClientError {
    fn from(err: MaildirDovecotStoreError) -> Self {
        Self::DovecotStore(err)
    }
}

impl From<MaildirFlagsAddError> for MaildirClientError {
    fn from(err: MaildirFlagsAddError) -> Self {
        Self::FlagsAdd(err)
    }
}

impl From<MaildirFlagsRemoveError> for MaildirClientError {
    fn from(err: MaildirFlagsRemoveError) -> Self {
        Self::FlagsRemove(err)
    }
}

impl From<MaildirFlagsSetError> for MaildirClientError {
    fn from(err: MaildirFlagsSetError) -> Self {
        Self::FlagsSet(err)
    }
}

impl From<MaildirCreateError> for MaildirClientError {
    fn from(err: MaildirCreateError) -> Self {
        Self::MaildirCreate(err)
    }
}

impl From<MaildirDeleteError> for MaildirClientError {
    fn from(err: MaildirDeleteError) -> Self {
        Self::MaildirDelete(err)
    }
}

impl From<MaildirListError> for MaildirClientError {
    fn from(err: MaildirListError) -> Self {
        Self::MaildirList(err)
    }
}

impl From<MaildirLoadError> for MaildirClientError {
    fn from(err: MaildirLoadError) -> Self {
        Self::MaildirLoad(err)
    }
}

impl From<MaildirRenameError> for MaildirClientError {
    fn from(err: MaildirRenameError) -> Self {
        Self::MaildirRename(err)
    }
}

impl From<MaildirEntryCopyError> for MaildirClientError {
    fn from(err: MaildirEntryCopyError) -> Self {
        Self::EntryCopy(err)
    }
}

impl From<MaildirEntryDeleteError> for MaildirClientError {
    fn from(err: MaildirEntryDeleteError) -> Self {
        Self::EntryDelete(err)
    }
}

impl From<MaildirEntryGetError> for MaildirClientError {
    fn from(err: MaildirEntryGetError) -> Self {
        Self::EntryGet(err)
    }
}

impl From<MaildirEntryListError> for MaildirClientError {
    fn from(err: MaildirEntryListError) -> Self {
        Self::EntryList(err)
    }
}

impl From<MaildirEntryLocateError> for MaildirClientError {
    fn from(err: MaildirEntryLocateError) -> Self {
        Self::EntryLocate(err)
    }
}

impl From<MaildirEntryLocateManyError> for MaildirClientError {
    fn from(err: MaildirEntryLocateManyError) -> Self {
        Self::EntryLocateMany(err)
    }
}

impl From<MaildirEntryMoveError> for MaildirClientError {
    fn from(err: MaildirEntryMoveError) -> Self {
        Self::EntryMove(err)
    }
}

impl From<MaildirEntryReadError> for MaildirClientError {
    fn from(err: MaildirEntryReadError) -> Self {
        Self::EntryRead(err)
    }
}

impl From<MaildirEntryStoreError> for MaildirClientError {
    fn from(err: MaildirEntryStoreError) -> Self {
        Self::EntryStore(err)
    }
}

impl From<MaildirFsError> for MaildirClientError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}
