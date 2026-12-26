//! # Entry locate many
//!
//! I/O-free coroutine locating many Maildir entries from one read of
//! each subdirectory, where [`maildir_entry_locate`] reads them per ID.
//!
//! [`maildir_entry_locate`]: crate::entry::locate::maildir_entry_locate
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
//! let maildir = app.maildir_load(&session, "inbox").unwrap();
//!
//! let ids = ["1700000000.1.M0P1.host", "1700000001.2.M0P1.host"];
//!
//! for (id, entry) in app.maildir_entry_locate_many(&maildir, &ids).unwrap() {
//!     println!("found {id} at {}", entry.path);
//! }
//! # }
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
