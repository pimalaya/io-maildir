//! # Maildir resolve
//!
//! I/O-free coroutines reading the mailbox arguments an application is
//! given: [`maildir_resolve`] opens the Maildir a name, a path or `inbox`
//! names, [`maildir_inbox`] finds the store's inbox, and
//! [`maildir_root_check`] refuses a root that is no directory.

use core::{error::Error, fmt};

use alloc::string::{String, ToString};

use io_free::io::Io;
use io_fs::{FsAsk, FsError, path::FsKind};
use log::debug;

use crate::{
    coroutine::{MaildirFsError, MaildirIo},
    maildir::{
        Maildir,
        load::{MaildirLoadError, maildir_load},
    },
    path::{MaildirFsPath, MaildirPath},
    store::{MaildirNameError, MaildirStore},
};

/// Failure causes of the coroutines of this module.
#[derive(Clone, Debug)]
pub enum MaildirResolveError {
    /// The store root is no directory.
    RootMissing(String),
    /// No Maildir answers to the mailbox argument.
    NotFound(String),
    /// The inbox was asked, no folder is named so and the root is no
    /// Maildir.
    InboxNotFound(String),
    /// The mailbox argument is refused.
    Name(MaildirNameError),
    /// The Maildir could not be opened.
    Load(MaildirLoadError),
    /// The host interrupted a request.
    Fs(MaildirFsError),
}

impl MaildirResolveError {
    /// Whether nothing answers to the mailbox argument, the inbox
    /// included.
    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::NotFound(_) | Self::InboxNotFound(_))
    }
}

impl fmt::Display for MaildirResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RootMissing(root) => write!(
                f,
                "Maildir root `{root}` does not exist or is not a directory"
            ),
            Self::NotFound(mailbox) => write!(f, "Maildir mailbox `{mailbox}` not found"),
            Self::InboxNotFound(mailbox) => write!(
                f,
                "Maildir mailbox `{mailbox}` not found: no folder is named so and the root is no Maildir; set `mailbox.alias.inbox`"
            ),
            Self::Name(err) => fmt::Display::fmt(err, f),
            Self::Load(err) => fmt::Display::fmt(err, f),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirResolveError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Load(err) => err.source(),
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirNameError> for MaildirResolveError {
    fn from(err: MaildirNameError) -> Self {
        Self::Name(err)
    }
}

/// Refuses a root that is not a directory, which a listing would read as
/// an empty store, hiding a typo in the root.
pub async fn maildir_root_check<V: MaildirIo>(
    io: Io<V>,
    store: &MaildirStore,
) -> Result<(), MaildirResolveError> {
    let root = &store.root;

    match io.path_meta(root.as_str()).await {
        Ok(meta) if meta.kind == FsKind::Dir => Ok(()),
        Err(FsError::Interrupted) => Err(interrupted(root)),
        _ => Err(MaildirResolveError::RootMissing(root.to_string())),
    }
}

/// Opens the Maildir the mailbox argument `mailbox` names.
///
/// The argument is a name [`MaildirStore::logical`] reads, or the
/// absolute path of the Maildir; `inbox` in any case, when no folder
/// answers to it, is [`maildir_inbox`]. Opening checks `cur`, `new` and
/// `tmp`.
pub async fn maildir_resolve<V: MaildirIo>(
    io: Io<V>,
    store: &MaildirStore,
    mailbox: &str,
) -> Result<Maildir, MaildirResolveError> {
    let name = store.logical(mailbox)?;

    match maildir_load(io, store, &MaildirPath::from(name.as_str())).await {
        Ok(maildir) => return Ok(maildir),
        Err(MaildirLoadError::NotDir(_)) => (),
        Err(err) => return Err(MaildirResolveError::Load(err)),
    }

    if !name.eq_ignore_ascii_case("inbox") {
        return Err(MaildirResolveError::NotFound(mailbox.to_string()));
    }

    match maildir_inbox(io, store).await? {
        Some(inbox) => Ok(inbox),
        None => Err(MaildirResolveError::InboxNotFound(mailbox.to_string())),
    }
}

/// The store's inbox: the root on Maildir++; on the fs layout a top-level
/// `inbox` in any case, else the root when it is a Maildir.
///
/// A root that cannot be read on the fs layout holds no inbox; only an
/// interruption fails.
pub async fn maildir_inbox<V: MaildirIo>(
    io: Io<V>,
    store: &MaildirStore,
) -> Result<Option<Maildir>, MaildirResolveError> {
    if !store.maildirpp {
        let entries = match io.dir_read(store.root.as_str()).await {
            Ok(entries) => entries,
            Err(FsError::Interrupted) => return Err(interrupted(&store.root)),
            Err(_) => return Ok(None),
        };

        for entry in entries {
            if !entry.name.eq_ignore_ascii_case("inbox") {
                continue;
            }

            if let Some(maildir) = load(io, store, &entry.name).await? {
                return Ok(Some(maildir));
            }
        }
    }

    load(io, store, "").await
}

/// The Maildir `name` names, `None` when it is none; only an interruption
/// fails.
async fn load<V: MaildirIo>(
    io: Io<V>,
    store: &MaildirStore,
    name: &str,
) -> Result<Option<Maildir>, MaildirResolveError> {
    let name = MaildirPath::from(name);

    match maildir_load(io, store, &name).await {
        Ok(maildir) => Ok(Some(maildir)),
        Err(MaildirLoadError::Fs(err)) if err.is_interrupted() => {
            Err(MaildirResolveError::Load(MaildirLoadError::Fs(err)))
        }
        Err(err) => {
            debug!("no maildir at {name}: {err}");
            Ok(None)
        }
    }
}

/// The failure of a request the host interrupted on `path`.
fn interrupted(path: &MaildirFsPath) -> MaildirResolveError {
    MaildirResolveError::Fs(MaildirFsError::new(path.clone(), FsError::Interrupted))
}
