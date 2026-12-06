//! I/O-free coroutines reading the bodies of listed Maildir entries.
//!
//! # Example
//!
//! ```rust,no_run
//! use io_maildir::client::{MaildirClient, MaildirClientStd};
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//! let maildir = client.maildir_load("inbox").unwrap();
//!
//! let entries = client.entry_list(&maildir).unwrap();
//! let entries: Vec<_> = entries.into_iter().collect();
//! let read = client.entry_read_readable(&maildir, &entries).unwrap();
//!
//! for entry in read.entries {
//!     println!("{} bytes at {}", entry.contents().len(), entry.path());
//! }
//! ```

use core::{error::Error, fmt};

use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec::Vec,
};

use io_free::io::Io;
use log::{debug, trace};

use crate::{
    coroutine::{MaildirFsError, MaildirIo, at},
    dovecot::dovecot_table,
    entry::{MaildirEntry, MaildirFullEntry, headers::strip_headers},
    flag::MaildirFlags,
    maildir::Maildir,
    options::MaildirOptions,
};

/// Failure causes of the entry reads.
#[derive(Clone, Debug)]
pub enum MaildirEntryReadError {
    /// An entry could not be read, or the host interrupted a read.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirEntryReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirEntryReadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Fs(err) => err.source(),
        }
    }
}

impl From<MaildirFsError> for MaildirEntryReadError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// The entries [`maildir_entry_read_readable`] read, and the ones it
/// could not.
#[derive(Clone, Debug, Default)]
pub struct MaildirEntriesRead {
    /// The entries read, bodies loaded.
    pub entries: BTreeSet<MaildirFullEntry>,
    /// The entries that could not be read, in the order given.
    pub unreadable: Vec<MaildirUnreadableEntry>,
}

/// An entry [`maildir_entry_read_readable`] could not read.
#[derive(Clone, Debug)]
pub struct MaildirUnreadableEntry {
    /// The entry as given.
    pub entry: MaildirEntry,
    /// The failure, naming the entry's path.
    pub error: MaildirFsError,
}

/// Reads the file of `entry`, listed from `maildir`.
///
/// The headers `options` name are stripped, and the custom keywords
/// resolved as they say, through the `dovecot-keywords` file of
/// `maildir` (one that cannot be read naming no keyword) and the
/// keyword header.
pub async fn maildir_entry_read<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    entry: &MaildirEntry,
    options: &MaildirOptions,
) -> Result<MaildirFullEntry, MaildirEntryReadError> {
    let table = dovecot_table(io, maildir, options.dovecot_keywords).await?;
    Ok(entry_read(io, entry, &table, options).await?)
}

/// Reads every one of `entries`, listed from `maildir`, as
/// [`maildir_entry_read`] reads one, the `dovecot-keywords` file read
/// once for all; the first entry that cannot be read fails them all,
/// naming its path.
pub async fn maildir_entry_read_many<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    entries: &[MaildirEntry],
    options: &MaildirOptions,
) -> Result<BTreeSet<MaildirFullEntry>, MaildirEntryReadError> {
    let table = dovecot_table(io, maildir, options.dovecot_keywords).await?;
    let mut read = BTreeSet::new();

    for entry in entries {
        read.insert(entry_read(io, entry, &table, options).await?);
    }

    Ok(read)
}

/// Reads `entries` as [`maildir_entry_read_many`] does, returning an
/// entry that cannot be read in [`MaildirEntriesRead::unreadable`]
/// rather than failing the whole batch.
///
/// Fits a listing, where one unreadable file should not hide the rest
/// of the Maildir. Only an interruption ends the reads.
pub async fn maildir_entry_read_readable<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    entries: &[MaildirEntry],
    options: &MaildirOptions,
) -> Result<MaildirEntriesRead, MaildirEntryReadError> {
    let table = dovecot_table(io, maildir, options.dovecot_keywords).await?;
    let mut read = MaildirEntriesRead::default();

    for entry in entries {
        match entry_read(io, entry, &table, options).await {
            Ok(full) => {
                read.entries.insert(full);
            }
            Err(error) if error.is_interrupted() => return Err(error.into()),
            Err(error) => {
                debug!("skip entry: {error}");
                let entry = entry.clone();
                read.unreadable
                    .push(MaildirUnreadableEntry { entry, error });
            }
        }
    }

    Ok(read)
}

/// Reads the file of `entry`, stripping the headers `options` name, and
/// resolves its keywords against an already-loaded `table`.
pub(crate) async fn entry_read<V: MaildirIo>(
    io: Io<V>,
    entry: &MaildirEntry,
    table: &BTreeMap<char, String>,
    options: &MaildirOptions,
) -> Result<MaildirFullEntry, MaildirFsError> {
    let path = entry.path();
    trace!("read entry at {path}");

    let contents = io.file_read(path.as_str()).await.map_err(at(path))?;

    let contents = if options.strip_headers.is_empty() {
        contents
    } else {
        let names: Vec<&str> = options.strip_headers.iter().map(String::as_str).collect();
        strip_headers(&contents, &names)
    };

    let mut full = MaildirFullEntry::from((entry.clone(), contents));
    let header = options.keywords_header;
    full.flags = MaildirFlags::with_keywords(&full.entry, &full.contents, table, header);

    Ok(full)
}

#[cfg(test)]
mod tests {
    use io_free::fs::{Fs, FsError};

    use crate::{coroutine::script::*, entry::read::*};

    const IO: Io<Fs> = Io::new();

    fn entries() -> Vec<MaildirEntry> {
        ["root/cur/1:2,S", "root/cur/2:2,S", "root/cur/3:2,S"]
            .map(MaildirEntry::from_path)
            .into()
    }

    #[test]
    fn an_unreadable_entry_is_returned_and_the_rest_read() {
        let maildir = Maildir::from_path("root");
        let entries = entries();
        let options = MaildirOptions::default();
        let steps = [
            Ask::file_read("root/cur/1:2,S").then(Reply::Bytes(b"a".into())),
            Ask::file_read("root/cur/2:2,S").fail(FsError::PermissionDenied),
            Ask::file_read("root/cur/3:2,S").then(Reply::Bytes(b"c".into())),
        ];

        let coroutine = maildir_entry_read_readable(IO, &maildir, &entries, &options);
        let read = script(coroutine, &steps).unwrap();
        assert_eq!(read.entries.len(), 2);
        assert_eq!(read.unreadable.len(), 1);
        assert_eq!(read.unreadable[0].error.path.as_str(), "root/cur/2:2,S");
    }

    #[test]
    fn an_interruption_ends_the_reads() {
        let maildir = Maildir::from_path("root");
        let entries = entries();
        let options = MaildirOptions::default();
        let steps = [Ask::file_read("root/cur/1:2,S").fail(FsError::Interrupted)];

        let coroutine = maildir_entry_read_readable(IO, &maildir, &entries, &options);
        let err = script(coroutine, &steps).unwrap_err();
        let MaildirEntryReadError::Fs(err) = err;
        assert!(err.is_interrupted());
    }
}
