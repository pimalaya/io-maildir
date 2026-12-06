//! I/O-free coroutine removing a Maildir entry for good.
//!
//! # Example
//!
//! ```rust,no_run
//! use io_maildir::client::{MaildirClient, MaildirClientStd};
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//! let maildir = client.maildir_load("inbox").unwrap();
//!
//! client.entry_delete(&maildir, "1700000000.1.M0P1.host").unwrap();
//! ```

use core::{error::Error, fmt};

use io_free::io::Io;
use log::{debug, trace};

use crate::{
    coroutine::{MaildirFsError, MaildirIo, at},
    entry::locate::{MaildirEntryLocateError, maildir_entry_locate},
    maildir::Maildir,
};

/// Failure causes of [`maildir_entry_delete`].
#[derive(Clone, Debug)]
pub enum MaildirEntryDeleteError {
    /// The entry could not be located.
    Locate(MaildirEntryLocateError),
    /// The entry file could not be removed.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirEntryDeleteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locate(err) => fmt::Display::fmt(err, f),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirEntryDeleteError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Locate(err) => err.source(),
            Self::Fs(err) => err.source(),
        }
    }
}

impl From<MaildirEntryLocateError> for MaildirEntryDeleteError {
    fn from(err: MaildirEntryLocateError) -> Self {
        Self::Locate(err)
    }
}

impl From<MaildirFsError> for MaildirEntryDeleteError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Locates the entry `id` of `maildir` and removes its file.
///
/// Unlike a flag removal, which rewrites the info suffix only, this
/// unlinks the message from disk. A missing entry fails the location.
pub async fn maildir_entry_delete<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    id: &str,
) -> Result<(), MaildirEntryDeleteError> {
    let path = maildir_entry_locate(io, maildir, id).await?.path;
    trace!("remove entry file at {path}");
    io.file_remove(path.as_str()).await.map_err(at(&path))?;
    debug!("deleted entry");
    Ok(())
}

#[cfg(test)]
mod tests {
    use io_free::fs::{Fs, FsKind};

    use crate::{coroutine::script::*, entry::delete::*};

    const IO: Io<Fs> = Io::new();

    #[test]
    fn the_located_file_is_removed() {
        let maildir = Maildir::from_path("root");
        let tree = [("root/cur/abc:2,S", FsKind::File)];
        let run = tree_of(&maildir, &tree);
        run.unwrap();
    }

    fn tree_of(maildir: &Maildir, files: &[(&str, FsKind)]) -> Result<(), MaildirEntryDeleteError> {
        let run = tree(maildir_entry_delete(IO, maildir, "abc"), &[files]);
        assert_eq!(
            run.asks.last(),
            Some(&Ask::FileRemove("root/cur/abc:2,S".into()))
        );
        run.output
    }
}
