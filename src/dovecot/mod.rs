//! # Dovecot keywords
//!
//! Dovecot-keywords sidecar: I/O-free load/store coroutines plus
//! pure parser/serialiser helpers under [`utils`].
//!
//! The helpers below give the slot letters of keywords to the entry
//! coroutines, as the options of the caller ask.

pub mod load;
pub mod store;
pub mod utils;

use alloc::{collections::BTreeMap, string::String, vec::Vec};

use io_free::io::Io;
use log::warn;

use crate::{
    coroutine::{MaildirFsError, MaildirIo},
    dovecot::{
        load::{MaildirDovecotLoadError, maildir_dovecot_load},
        store::{MaildirDovecotStoreError, maildir_dovecot_store},
        utils::{allocate_keyword_slot, keyword_slot},
    },
    entry::MaildirUnique,
    maildir::Maildir,
};

/// The name of the slot table at the root of a Maildir.
pub(crate) const FILENAME: &str = "dovecot-keywords";

/// The slot table of `maildir`, empty when `dovecot` is off or the file
/// cannot be read.
///
/// Unlike a write, which fails rather than allocate slots against a
/// table it could not load, a read degrades to unresolved keywords: a
/// sidecar is optional, and a mailbox stays readable whatever state its
/// own is in. An interruption still ends the read.
pub(crate) async fn dovecot_table<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    dovecot: bool,
) -> Result<BTreeMap<char, String>, MaildirFsError> {
    if !dovecot {
        return Ok(BTreeMap::new());
    }

    match maildir_dovecot_load(io, maildir).await {
        Ok(table) => Ok(table),
        Err(MaildirDovecotLoadError::Fs(err)) if err.is_interrupted() => Err(err),
        Err(err) => {
            let path = maildir.path();
            warn!("could not load dovecot keywords at {path}: {err}");
            Ok(BTreeMap::new())
        }
    }
}

/// The slot letters of `keywords` in the table of `maildir`, slots
/// allocated for the keywords it does not name yet, the table stored
/// when it grew (its temporary file named after `unique`).
///
/// A keyword that gets no slot (every slot taken, or a name that would
/// not read back) is dropped with a warning.
pub(crate) async fn dovecot_allocate<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    keywords: &[String],
    unique: &MaildirUnique,
) -> Result<Vec<char>, MaildirDovecotStoreError> {
    let mut table = maildir_dovecot_load(io, maildir).await?;
    let len = table.len();
    let mut letters = Vec::new();

    for keyword in keywords {
        match allocate_keyword_slot(&mut table, keyword) {
            Some(letter) => letters.push(letter),
            None => {
                let path = maildir.path();
                warn!("no dovecot-keywords slot for keyword {keyword:?} at {path}, dropping it");
            }
        }
    }

    if table.len() != len {
        maildir_dovecot_store(io, maildir, &table, unique).await?;
    }

    Ok(letters)
}

/// The slot letters the table of `maildir` already names `keywords` by,
/// allocating none.
///
/// A keyword the table does not name is on no message of this Maildir
/// either, so a removal naming it has nothing to remove, and minting a
/// slot would grow the table towards its twenty-six letters one
/// spurious removal at a time.
pub(crate) async fn dovecot_lookup<V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    keywords: &[String],
) -> Result<Vec<char>, MaildirDovecotLoadError> {
    let table = maildir_dovecot_load(io, maildir).await?;
    let letters = keywords.iter().filter_map(|k| keyword_slot(&table, k));
    Ok(letters.collect())
}
