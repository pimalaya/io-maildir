//! # Maildir rename
//!
//! I/O-free coroutine renaming a Maildir directory.
//!
//! ## Example
//!
//! ```rust,no_run
//! # #[cfg(all(feature = "client", feature = "std"))]
//! # {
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
//! app.maildir_rename(&session, "inbox", "archive").unwrap();
//! # }
//! ```

use core::{error::Error, fmt};

use alloc::{collections::BTreeSet, format, vec::Vec};

use io_free::io::Io;
use log::debug;

use crate::{
    coroutine::{MaildirFsError, MaildirIo, dir_entries, rename},
    path::{MaildirFsPath, MaildirPath},
    store::MaildirStore,
};

/// Failure causes of [`maildir_rename`].
#[derive(Clone, Debug)]
pub enum MaildirRenameError {
    /// A name resolves to the store root, outside it or onto a
    /// subdirectory.
    NotAFolder(MaildirPath),
    /// A Maildir++ folder the rename would land on already exists.
    TargetExists(MaildirFsPath),
    /// The store root could not be read, or a folder renamed.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirRenameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAFolder(name) => write!(
                f,
                "Maildir rename failed: `{name}` names no folder below the store root"
            ),
            Self::TargetExists(path) => write!(f, "Maildir rename failed: {path} already exists"),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirRenameError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
            _ => None,
        }
    }
}

impl From<MaildirFsError> for MaildirRenameError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Renames the Maildir `from` to `to`, both logical mailbox paths
/// resolved through `store`. Crossing parents is fine in either layout:
/// fs moves the directory tree, Maildir++ renames the flat dotted entry
/// and every `.<from>.*` entry of the root holding its children, as the
/// fs move takes them along, after the root is read.
///
/// A name [`MaildirStore::names_folder`] rejects is refused before any
/// request, nothing renamed.
pub async fn maildir_rename<V: MaildirIo>(
    io: Io<V>,
    store: &MaildirStore,
    from: &MaildirPath,
    to: &MaildirPath,
) -> Result<(), MaildirRenameError> {
    let mut names = [from, to].into_iter();
    if let Some(name) = names.find(|name| !store.names_folder(name)) {
        return Err(MaildirRenameError::NotAFolder(name.clone()));
    }

    let from = store.resolve(from);
    let to = store.resolve(to);

    let pairs = if store.maildirpp {
        let entries = dir_entries(io, &store.root).await?;
        let names = entries
            .into_iter()
            .map(|entry| store.root.join(&entry.name));
        maildirpp_pairs(from, to, &names.collect())?
    } else {
        vec![(from, to)]
    };

    for (from, to) in &pairs {
        rename(io, from, to).await?;
    }

    debug!("renamed maildir");
    Ok(())
}

/// The renames a Maildir++ rename of `from` to `to` makes: `from` itself
/// then every entry of `names`, the root's, named `<from>.*`.
///
/// Refuses a rename landing on an existing entry, so no folder is merged
/// into another.
fn maildirpp_pairs(
    from: MaildirFsPath,
    to: MaildirFsPath,
    names: &BTreeSet<MaildirFsPath>,
) -> Result<Vec<(MaildirFsPath, MaildirFsPath)>, MaildirRenameError> {
    let prefix = format!("{from}.");
    let mut pairs = vec![(from, to.clone())];

    for name in names {
        if let Some(rest) = name.as_str().strip_prefix(&prefix) {
            let target = MaildirFsPath::from(format!("{to}.{rest}"));
            pairs.push((name.clone(), target));
        }
    }

    if let Some((_, target)) = pairs.iter().find(|(_, target)| names.contains(target)) {
        return Err(MaildirRenameError::TargetExists(target.clone()));
    }

    Ok(pairs)
}
