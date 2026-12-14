//! # Maildir entries
//!
//! Maildir entries: the [`MaildirEntry`] lightweight handle, the
//! [`MaildirFullEntry`] body-carrying entry and the [`MaildirUnique`]
//! inputs a delivered entry is named after.
//!
//! The I/O-free coroutines for the delivery protocol and the entry
//! lifecycle (store, get, read, list, locate, copy, move, delete) live
//! in the submodules next to this file, alongside the RFC 5322 header
//! helpers under [`headers`].

pub mod copy;
pub mod delete;
pub mod get;
pub mod headers;
pub mod list;
pub mod locate;
pub mod locate_many;
pub mod r#move;
pub mod read;
pub mod store;

use core::{
    fmt::Write as _,
    hash::{Hash, Hasher},
    time::Duration,
};

use alloc::{string::String, vec::Vec};
#[cfg(feature = "parser")]
use mail_parser::{Message, MessageParser};

use crate::{flag::MaildirFlags, maildir::SEPARATOR, path::MaildirFsPath};

/// How many times the subdirectories are read while a name they list
/// turns out gone, before a listing or a lookup gives up.
pub(crate) const MAX_DIR_READS: u8 = 3;

/// The inputs a delivered entry is named after, given to the coroutine
/// before it runs: the core keeps no state and asks no clock, so the
/// same inputs give the same name.
///
/// [`MaildirUnique::draw`] reads them from the process (`std` feature).
/// A caller drawing its own gives each delivery a `counter` it gave to
/// no other in the process, which keeps two deliveries of one clock
/// tick apart.
///
/// Each operation needs inputs of its own: given twice, they name two
/// entries alike, and the second delivery fails rather than replace the
/// first. There is no default, which would be such a reuse.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct MaildirUnique {
    /// The wall clock, as the time since the Unix epoch.
    pub time: Duration,
    /// The id of the delivering process.
    pub pid: u32,
    /// A number given to no other delivery of the process.
    pub counter: u32,
    /// The host name.
    pub hostname: String,
}

#[cfg(feature = "std")]
impl MaildirUnique {
    /// Reads the inputs of the next name from the process: the system
    /// clock, the process id, a process-wide counter and the host name.
    ///
    /// A clock set before the Unix epoch reads as the epoch, and a host
    /// name that is not valid UTF-8 as none.
    pub fn draw() -> Self {
        use std::{
            process,
            sync::atomic::{AtomicU32, Ordering},
            time::{SystemTime, UNIX_EPOCH},
        };

        use gethostname::gethostname;

        /// The count of inputs drawn by this process, every client
        /// included, so no two get the same counter.
        static COUNTER: AtomicU32 = AtomicU32::new(0);

        let time = SystemTime::now().duration_since(UNIX_EPOCH);

        Self {
            time: time.unwrap_or_default(),
            pid: process::id(),
            counter: COUNTER.fetch_add(1, Ordering::Relaxed),
            hostname: gethostname().into_string().unwrap_or_default(),
        }
    }
}

/// Returns `true` when no file name of a Maildir whose info separator
/// is `separator` can hold `c`: NUL and `/` anywhere, and `\` and `:`
/// too off the colon, such a Maildir sitting on a filesystem that
/// reserves them.
pub(crate) fn is_reserved(c: char, separator: char) -> bool {
    matches!(c, '\0' | '/') || (separator != SEPARATOR && matches!(c, '\\' | ':'))
}

/// Mints a Maildir unique name following the delivery convention:
/// `{secs}.#{counter:x}M{nanos}P{pid}.{hostname}`.
///
/// A character of the hostname the name cannot hold, the separator
/// included, is written in octal (`\057` for `/`, `\072` for `:`), or
/// `_` off the colon, where the backslash is reserved too.
///
/// Used by the store, copy and move coroutines so a relocated entry
/// never reuses the source basename, which may carry foreign,
/// folder-specific metadata such as mbsync's `,U=<uid>` infix.
pub(crate) fn mint_id(unique: &MaildirUnique, separator: char) -> String {
    let MaildirUnique {
        time,
        pid,
        counter,
        hostname,
    } = unique;
    let (secs, nanos) = (time.as_secs(), time.subsec_nanos());
    let mut id = format!("{secs}.#{counter:x}M{nanos}P{pid}.");

    for c in hostname.chars() {
        if c != separator && !is_reserved(c, separator) {
            id.push(c);
        } else if separator == SEPARATOR {
            let _ = write!(id, "\\{:03o}", c as u32);
        } else {
            id.push('_');
        }
    }

    id
}

/// A Maildir entry: on-disk path, body bytes and flags.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct MaildirFullEntry {
    pub(crate) entry: MaildirEntry,
    pub(crate) contents: Vec<u8>,
    pub(crate) flags: MaildirFlags,
}

impl MaildirFullEntry {
    /// Returns the on-disk path of the entry file.
    pub fn path(&self) -> &MaildirFsPath {
        &self.entry.path
    }

    /// Returns the flags of the entry.
    ///
    /// An entry the client read carries its custom keywords resolved
    /// through the client's own `dovecot_keywords` and
    /// `keywords_header`; one built by hand carries the filename
    /// letters alone.
    pub fn flags(&self) -> &MaildirFlags {
        &self.flags
    }

    /// Returns the entry id (filename before the info-section
    /// separator).
    pub fn id(&self) -> Option<&str> {
        self.entry.id()
    }

    /// Returns the raw body bytes.
    pub fn contents(&self) -> &[u8] {
        &self.contents
    }

    /// Parses the full message, headers and body, with mail-parser.
    #[cfg(feature = "parser")]
    pub fn parsed(&self) -> Option<Message<'_>> {
        MessageParser::new().parse(&self.contents)
    }

    /// Parses only the minimal headers with mail-parser.
    #[cfg(feature = "parser")]
    pub fn headers(&self) -> Option<Message<'_>> {
        MessageParser::new()
            .with_minimal_headers()
            .parse(&self.contents)
    }
}

impl From<MaildirFullEntry> for Vec<u8> {
    fn from(msg: MaildirFullEntry) -> Self {
        msg.contents
    }
}

impl From<(MaildirEntry, Vec<u8>)> for MaildirFullEntry {
    fn from((entry, contents): (MaildirEntry, Vec<u8>)) -> Self {
        let flags = entry.flags();
        Self {
            entry,
            contents,
            flags,
        }
    }
}

impl Hash for MaildirFullEntry {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.entry.path.hash(state);
    }
}

/// Lightweight handle to a Maildir entry file (path only, no body).
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct MaildirEntry {
    pub(crate) path: MaildirFsPath,
    /// Character between the id and the info section of the file name.
    pub separator: char,
}

impl MaildirEntry {
    /// Wraps `path` as an entry handle, its info separator the colon.
    ///
    /// [`Maildir::entry`](crate::maildir::Maildir::entry) gives the
    /// handle of an entry in a Maildir with another one.
    pub fn from_path(path: impl Into<MaildirFsPath>) -> Self {
        Self {
            path: path.into(),
            separator: SEPARATOR,
        }
    }

    /// Returns the on-disk path of the entry file.
    pub fn path(&self) -> &MaildirFsPath {
        &self.path
    }

    /// Returns the entry id (filename before the info-section
    /// separator).
    pub fn id(&self) -> Option<&str> {
        let file_name = self.path.file_name()?;

        Some(match file_name.rsplit_once(self.separator) {
            Some((id, _)) => id,
            None => file_name,
        })
    }

    /// Parses the flags encoded in the filename.
    pub fn flags(&self) -> MaildirFlags {
        MaildirFlags::from(self)
    }
}

impl From<MaildirFsPath> for MaildirEntry {
    fn from(path: MaildirFsPath) -> Self {
        Self::from_path(path)
    }
}

impl From<MaildirEntry> for MaildirFsPath {
    fn from(entry: MaildirEntry) -> Self {
        entry.path
    }
}

#[cfg(test)]
mod tests {
    use core::time::Duration;

    use crate::entry::{MaildirUnique, mint_id};

    /// Fixed inputs of a name, every one distinct.
    fn unique(hostname: &str) -> MaildirUnique {
        MaildirUnique {
            time: Duration::new(1, 2),
            pid: 3,
            counter: 4,
            hostname: hostname.into(),
        }
    }

    #[cfg(feature = "std")]
    #[test]
    fn two_draws_never_share_a_counter() {
        let first = MaildirUnique::draw();
        let second = MaildirUnique::draw();

        assert_ne!(first.counter, second.counter);
        assert_eq!(first.pid, second.pid);
    }

    #[test]
    fn the_name_is_made_of_the_answers_alone() {
        assert_eq!(mint_id(&unique("host"), ':'), "1.#4M2P3.host");
        assert_eq!(mint_id(&unique("host"), ':'), "1.#4M2P3.host");
    }

    #[test]
    fn the_name_escapes_the_separator_of_its_maildir() {
        assert_eq!(mint_id(&unique("a;b"), ':'), "1.#4M2P3.a;b");
        assert_eq!(mint_id(&unique("a;b"), ';'), "1.#4M2P3.a_b");
    }

    #[test]
    fn a_hostname_adds_no_path_segment_nor_info_section_to_the_name() {
        let name = mint_id(&unique("mail/host:25\0x"), ':');
        assert_eq!(name, "1.#4M2P3.mail\\057host\\07225\\000x");

        let name = mint_id(&unique("mail/host:25\0x;y\\z"), ';');
        assert_eq!(name, "1.#4M2P3.mail_host_25_x_y_z");
    }
}
