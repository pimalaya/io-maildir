//! # PIM
//!
//! Maildir as a backend of io-pim's contract: [`MaildirPimBackend`] lists
//! the Maildirs of a store and the envelopes of one, and delivers a
//! message to one, over the filesystem requests of the library, no
//! session kept.

use core::{cmp::Reverse, error::Error};

use alloc::{
    string::{String, ToString},
    vec,
    vec::Vec,
};

use chrono::{FixedOffset, TimeZone};
use io_free::io::Io;
use io_pim::{
    error::{PimError, PimErrorCode, Result},
    mail::{
        envelope::{PimAddress, PimEnvelope, PimEnvelopeList, PimEnvelopes},
        flag::{PimFlag, PimFlagIana, pim_flags},
        header::{pim_header_decode, pim_message_id},
        mailbox::{PimMailbox, PimMailboxList, PimMailboxRole, PimMailboxes},
        message::PimMessageAdd,
        part::{pim_media_type, pim_part_is_protocol, pim_part_marks_attachment},
    },
};
use mime::{
    header::marker::{DATE, FROM, IN_REPLY_TO, MESSAGE_ID, TO},
    tree::{body::MimeBodyNode, cst::MimeCst, entity::MimeEntity},
    value::address::{MimeAddressList, MimeMailbox},
};

use crate::{
    coroutine::MaildirIo,
    entry::{
        MaildirUnique, list::maildir_entry_list, read::maildir_entry_read_readable,
        store::maildir_entry_store,
    },
    flag::MaildirFlag,
    maildir::{
        MaildirSubdir,
        list::maildir_list,
        resolve::{MaildirResolveError, maildir_inbox, maildir_resolve, maildir_root_check},
    },
    options::MaildirOptions,
    store::MaildirStore,
};

/// The Maildir backend: a store and how its entries read (the custom
/// keywords), no session.
pub struct MaildirPimBackend {
    /// The store holding the Maildirs.
    pub store: MaildirStore,
    /// How the entries read.
    pub options: MaildirOptions,
}

impl<V: MaildirIo> PimMailboxList<V> for MaildirPimBackend {
    /// Every Maildir under the root sorted by name, the root named after
    /// the inbox, no counts; an unreadable folder is an item error.
    async fn mailbox_list(&mut self, io: Io<V>, _counts: bool) -> Result<PimMailboxes> {
        let store = &self.store;
        maildir_root_check(io, store).await.map_err(backend)?;
        let inbox = maildir_inbox(io, store).await.map_err(backend)?;
        let root_name = store.root_name(inbox.as_ref());
        let listing = maildir_list(io, store).await.map_err(backend)?;

        let mut mailboxes: Vec<PimMailbox> = listing
            .maildirs
            .iter()
            .map(|maildir| PimMailbox {
                id: maildir.path().to_string(),
                name: match store.relative_name(maildir) {
                    name if name.is_empty() => root_name.to_string(),
                    name => name,
                },
                role: (inbox.as_ref() == Some(maildir)).then_some(PimMailboxRole::Inbox),
                total: None,
                unread: None,
            })
            .collect();
        mailboxes.sort_by(|a, b| a.name.cmp(&b.name));

        let errors = listing.unreadable.into_iter().map(|folder| {
            let err = PimError {
                code: PimErrorCode::MailboxUnreadable,
                text: String::from("Cannot read the Maildir folder"),
                sources: vec![folder.error.to_string()],
            };
            (Some(folder.path.to_string()), err)
        });

        let errors = errors.collect();
        Ok(PimMailboxes { mailboxes, errors })
    }
}

impl<V: MaildirIo> PimEnvelopeList<V> for MaildirPimBackend {
    /// Every message file read, 64 at a time, sorted by `Date:` most
    /// recent first (undated last, ties in path order), paged in memory,
    /// the total counting every file. An unreadable file then one holding
    /// no header field are item errors of the first page. Every envelope
    /// tells whether its message holds an attachment.
    async fn envelope_list(
        &mut self,
        io: Io<V>,
        mailbox: &str,
        page: u32,
        size: Option<u32>,
        _attachment: bool,
    ) -> Result<PimEnvelopes> {
        let maildir = maildir_resolve(io, &self.store, mailbox).await;
        let maildir = maildir.map_err(resolve)?;
        let entries = maildir_entry_list(io, &maildir).await;
        let entries = Vec::from_iter(entries.map_err(failed)?);
        let (mut envelopes, mut errors, mut headerless) = (Vec::new(), Vec::new(), Vec::new());

        for chunk in entries.chunks(64) {
            let read = maildir_entry_read_readable(io, &maildir, chunk, &self.options).await;
            let read = read.map_err(failed)?;

            for entry in &read.entries {
                let id = entry.id().unwrap_or_default().to_string();
                match envelope(entry.contents()) {
                    None => headerless.push(id),
                    Some(envelope) => envelopes.push(PimEnvelope {
                        id,
                        flags: pim_flags(entry.flags().iter().map(flag)),
                        ..envelope
                    }),
                }
            }

            for unreadable in read.unreadable {
                let err = PimError {
                    code: PimErrorCode::MessageUnreadable,
                    text: String::from("Cannot read the message file"),
                    sources: vec![unreadable.error.to_string()],
                };
                errors.push((unreadable.entry.id().map(String::from), err));
            }
        }

        for id in headerless {
            let text = "Cannot parse the message: it holds no header field";
            let err = PimError::new(PimErrorCode::MessageUnreadable, text);
            errors.push((Some(id), err));
        }

        if page > 1 {
            errors.clear();
        }

        envelopes.sort_by_key(|envelope| Reverse(envelope.date));
        let count = envelopes.len() as u64;
        let more = size.is_some_and(|size| u64::from(page) * u64::from(size) < count);

        if let Some(size) = size {
            let skip = (page.max(1) - 1) as usize * size as usize;
            envelopes = envelopes
                .into_iter()
                .skip(skip)
                .take(size as usize)
                .collect();
        }

        let total = Some(entries.len() as u64);
        Ok(PimEnvelopes {
            envelopes,
            more,
            total,
            errors,
        })
    }
}

impl<V: MaildirIo> PimMessageAdd<V> for MaildirPimBackend {
    /// Delivers the message to `cur/` of the Maildir the name resolves to,
    /// its flags in its file name, a keyword kept as the options say; its
    /// id the unique name it got.
    async fn message_add(
        &mut self,
        io: Io<V>,
        mailbox: &str,
        message: &[u8],
        flags: &[PimFlag],
    ) -> Result<Option<String>> {
        let maildir = maildir_resolve(io, &self.store, mailbox).await;
        let maildir = maildir.map_err(resolve)?;
        let flags = flags.iter().map(|flag| match flag.iana {
            Some(PimFlagIana::Seen) => MaildirFlag::Seen,
            Some(PimFlagIana::Answered) => MaildirFlag::Replied,
            Some(PimFlagIana::Flagged) => MaildirFlag::Flagged,
            Some(PimFlagIana::Draft) => MaildirFlag::Draft,
            Some(PimFlagIana::Deleted) => MaildirFlag::Trashed,
            Some(PimFlagIana::Forwarded) => MaildirFlag::Passed,
            _ => MaildirFlag::Keyword(flag.raw.clone()),
        });
        let (flags, contents) = (flags.collect(), message.to_vec());
        let (cur, unique) = (MaildirSubdir::Cur, MaildirUnique::draw());
        let store =
            maildir_entry_store(io, &maildir, cur, &flags, contents, &self.options, &unique);
        Ok(Some(store.await.map_err(failed)?.id))
    }
}

/// The envelope of a raw message, its id and flags left to the caller,
/// `None` when it holds no header field (RFC 5322 section 2.2).
fn envelope(raw: &[u8]) -> Option<PimEnvelope> {
    let message = MimeCst::parse(raw);
    let root = &message.root;
    let ftext =
        |name: &[u8]| !name.is_empty() && name.iter().all(|b| matches!(b, 33..=57 | 59..=126));

    if !root.header.fields().any(|field| ftext(field.name())) {
        return None;
    }

    let addresses = |list: Option<MimeAddressList>| {
        let Some(list) = list else {
            return Vec::new();
        };
        let address = |mailbox: &MimeMailbox| {
            let email = mailbox.address.clone().filter(|email| !email.is_empty())?;
            let name = mailbox.name.clone();
            Some(PimAddress { name, email })
        };
        list.mailboxes().filter_map(address).collect()
    };
    let ids = |ids: Option<Vec<String>>| {
        let ids = ids.unwrap_or_default();
        Vec::from_iter(ids.iter().filter_map(|id| pim_message_id(id)))
    };
    let date = root.header::<DATE>().filter(|date| date.is_valid());
    let date = date.and_then(|date| {
        let offset = FixedOffset::east_opt(i32::from(date.offset) * 60)?;
        offset.timestamp_opt(date.to_unix_seconds(), 0).single()
    });
    let subject = root
        .header
        .get("Subject")
        .map(|field| pim_header_decode(field.value()));

    Some(PimEnvelope {
        message_id: ids(root.header::<MESSAGE_ID>()).into_iter().next(),
        in_reply_to: ids(root.header::<IN_REPLY_TO>()),
        subject: subject.filter(|subject| !subject.is_empty()),
        from: addresses(root.header::<FROM>()),
        to: addresses(root.header::<TO>()),
        date,
        size: Some(raw.len() as u64),
        has_attachment: Some(has_attachment(root, false)),
        ..Default::default()
    })
}

/// Whether a part, or a leaf under it, marks its message as holding an
/// attachment, an attached message being a leaf.
fn has_attachment(part: &MimeEntity, protocol: bool) -> bool {
    let mime = match part.header.get("Content-Type") {
        Some(field) => {
            let value = String::from_utf8_lossy(field.value());
            let media = value.split(';').next().unwrap_or_default();
            let (kind, subtype) = media.split_once('/').unwrap_or_default();
            pim_media_type(kind.trim().as_bytes(), subtype.trim().as_bytes())
        }
        None => match &part.body {
            MimeBodyNode::Message(_) => String::from("message/rfc822"),
            _ => String::from("text/plain"),
        },
    };

    let MimeBodyNode::Multipart(multipart) = &part.body else {
        let disposition = part.disposition().map(|disposition| disposition.kind);
        let content_id = part.header.get("Content-ID").is_some_and(|field| {
            let id = String::from_utf8_lossy(field.value());
            let id = id.trim().strip_prefix('<').unwrap_or(id.trim());
            !id.strip_suffix('>').unwrap_or(id).trim().is_empty()
        });
        let disposition = disposition.as_deref().map(str::as_bytes);
        return pim_part_marks_attachment(&mime, disposition, content_id, protocol);
    };

    let subtype = mime.strip_prefix("multipart/").unwrap_or_default();
    let mut parts = multipart.parts.iter().enumerate();
    parts.any(|(index, part)| {
        let protocol = pim_part_is_protocol(subtype.as_bytes(), index + 1);
        has_attachment(&part.entity, protocol)
    })
}

/// The flag of a Maildir letter, the keyword it stands for in its
/// canonical spelling; a custom keyword as spelled.
fn flag(flag: &MaildirFlag) -> PimFlag {
    PimFlag::from_iana(match flag {
        MaildirFlag::Seen => PimFlagIana::Seen,
        MaildirFlag::Replied => PimFlagIana::Answered,
        MaildirFlag::Flagged => PimFlagIana::Flagged,
        MaildirFlag::Draft => PimFlagIana::Draft,
        MaildirFlag::Trashed => PimFlagIana::Deleted,
        MaildirFlag::Passed => PimFlagIana::Forwarded,
        MaildirFlag::Keyword(keyword) => return PimFlag::from_raw(keyword.clone()),
    })
}

/// A mailbox argument no Maildir answers to, under `mailbox-not-found`.
fn resolve(err: MaildirResolveError) -> PimError {
    match err.is_not_found() {
        true => PimError::caused(PimErrorCode::MailboxNotFound, &err),
        false => failed(err),
    }
}

/// A coroutine failure, under `backend`, its causes kept.
fn failed(err: impl Error) -> PimError {
    PimError::caused(PimErrorCode::Backend, &err)
}

/// A coroutine failure, under `backend`.
fn backend(err: impl ToString) -> PimError {
    PimError::new(PimErrorCode::Backend, err)
}
