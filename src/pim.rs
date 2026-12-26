//! # PIM
//!
//! Maildir as a backend of io-pim's contract: [`MaildirPimConfig`] lists
//! the Maildirs of a store and the envelopes of one, searches them, reads
//! a message and delivers one to a Maildir, writes the flags of its
//! entries, copies, moves and deletes them, over the filesystem requests
//! of the library. Its session is `()`: it opens and closes nothing, each
//! call reading the store anew.
//!
//! It declares what it serves, each capability with its level and its
//! note (io-pim's `PimCapabilities`), the others answered `Unsupported`.

use core::error::Error;

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

use io_free::io::Io;
use io_fs::{FsAsk, path::FsKind};
use io_pim::{
    capability::{
        PimCapabilities, PimCapability as C, PimSearchOption as O,
        PimSupport::{self, Full, None as Not, Partial},
        pim_capability_support,
    },
    error::{PimError, PimErrorCode, Result},
    mail::{
        envelope::{
            PimEnvelope, PimEnvelopeList, PimEnvelopeListParams, PimEnvelopes, pim_envelope,
            pim_envelopes_page,
        },
        flag::{
            PimFlag, PimFlagIana, PimFlagOp, PimFlagWrite, PimFlagWriteParams, PimFlagged,
            pim_flag_spellings, pim_flags,
        },
        mailbox::{
            PimMailbox, PimMailboxCreate, PimMailboxCreateParams, PimMailboxCreated,
            PimMailboxDelete, PimMailboxDeleteParams, PimMailboxDeleted, PimMailboxList,
            PimMailboxListParams, PimMailboxRename, PimMailboxRenameParams, PimMailboxRenamed,
            PimMailboxRole, PimMailboxes, pim_mailbox_duplicate, pim_mailbox_holds,
            pim_mailbox_level,
        },
        message::{
            PimDeletion, PimMessage, PimMessageAdd, PimMessageAddParams, PimMessageAdded,
            PimMessageCopy, PimMessageCopyParams, PimMessageGet, PimMessageGetParams,
            PimMessageMove, PimMessageTrash, PimMessagesDeleted, PimMessagesDone, PimSubmit,
            pim_message_missing,
        },
        search::{PimEnvelopeSearch, PimEnvelopeSearchParams, PimSearchFilter, pim_envelopes_sort},
        vacation::{PimVacationGet, PimVacationSet},
    },
    session::{PimBackend, PimSessionOpen},
};
use io_pimdir::{
    pim::{pim_search_flags, pim_search_hit},
    search::mail::PimdirMail,
};
use secrecy::SecretString;

use crate::{
    coroutine::MaildirIo,
    entry::{
        copy::maildir_entry_copy,
        delete::maildir_entry_delete,
        get::{MaildirEntryGetError, maildir_entry_get},
        list::maildir_entry_list,
        locate::MaildirEntryLocateError,
        locate_many::maildir_entry_locate_many,
        r#move::maildir_entry_move,
        read::maildir_entry_read_readable,
        store::maildir_entry_store,
    },
    flag::{
        MaildirFlag, add::maildir_flags_add, remove::maildir_flags_remove, set::maildir_flags_set,
    },
    maildir::{
        Maildir, MaildirSubdir,
        create::maildir_create,
        delete::maildir_delete,
        list::maildir_list,
        rename::maildir_rename,
        resolve::{MaildirResolveError, maildir_inbox, maildir_resolve, maildir_root_check},
    },
    options::MaildirOptions,
    path::MaildirPath,
    store::MaildirStore,
};

/// What a keyword flag is, the header mode only reading.
const KEYWORD: &str = "needs `maildir.keywords.dovecot`, unseen by others";

/// The Maildir backend: a store and how its entries read (the custom
/// keywords), no session.
pub struct MaildirPimConfig {
    /// The store holding the Maildirs.
    pub store: MaildirStore,
    /// How the entries read.
    pub options: MaildirOptions,
}

impl MaildirPimConfig {
    /// Refuses a level `name` holding `/`, named `cur`, `new` or `tmp`,
    /// starting with a dot, which the listing hides, or holding one on
    /// Maildir++, where it delimits the hierarchy.
    pub fn level(&self, name: &str) -> Result<()> {
        pim_mailbox_level(name, '/')?;

        let text = match name {
            "cur" | "new" | "tmp" => {
                format!("Maildir folder name `{name}` is reserved: it names a Maildir subdirectory")
            }
            _ if name.starts_with('.') => {
                format!(
                    "Maildir folder name `{name}` must not start with a dot: it would be hidden"
                )
            }
            _ if self.store.maildirpp && name.contains('.') => format!(
                "Maildir++ folder name `{name}` must not hold a dot: it delimits the hierarchy"
            ),
            _ => return Ok(()),
        };
        Err(backend(text))
    }

    /// Refuses to create the Maildir `path` when taken: by a folder as
    /// `mailbox-duplicate`, by any other file uncoded.
    pub async fn vacant<V: MaildirIo>(&self, io: Io<V>, path: &str) -> Result<()> {
        let target = self.store.resolve(&MaildirPath::from(path));
        match io.path_meta(target.as_str()).await {
            Ok(meta) if meta.kind == FsKind::Dir => Err(pim_mailbox_duplicate(path, None)),
            Ok(_) => Err(backend(format!(
                "Cannot create Maildir `{path}`: a file of that name is in the way"
            ))),
            Err(_) => Ok(()),
        }
    }

    /// Refuses to `verb` the store root, named as the listing names it.
    async fn refuse_root<V: MaildirIo>(
        &self,
        io: Io<V>,
        maildir: &Maildir,
        verb: &str,
    ) -> Result<()> {
        if !self.store.relative_name(maildir).is_empty() {
            return Ok(());
        }

        let inbox = maildir_inbox(io, &self.store).await.ok().flatten();
        let name = self.store.root_name(inbox.as_ref());
        Err(backend(format!(
            "Cannot {verb} Maildir `{name}`: it is the store root"
        )))
    }

    /// The Maildirs `from` and `to` resolve to, and the ids of `ids` the
    /// first holds, each entry once, beside the error of each unknown id.
    async fn located<'a, V: MaildirIo>(
        &self,
        io: Io<V>,
        from: &str,
        to: &str,
        ids: &[&'a str],
    ) -> Result<(Maildir, Maildir, Found<'a>)> {
        let source = maildir_resolve(io, &self.store, from).await;
        let source = source.map_err(resolve)?;
        let target = maildir_resolve(io, &self.store, to).await;
        let target = target.map_err(resolve)?;
        let found = found(io, &source, ids).await?;
        Ok((source, target, found))
    }
}

/// The ids a Maildir holds, each entry once, and the error of each unknown
/// id, each once.
type Found<'a> = (Vec<&'a str>, Vec<(Option<String>, PimError)>);

/// Maildir, the query evaluated by the host.
impl PimCapabilities for MaildirPimConfig {
    const CAPABILITIES: &'static [(C, PimSupport)] = &[
        (C::MailboxList, Full),
        (C::EnvelopeList, Full),
        (C::MessageRead, Full),
        (C::AttachmentList, Full),
        (C::MessageMove, Full),
        (C::FlagsSeen, Full),
        (C::FlagsFlagged, Full),
        (C::Search(O::Text), Full),
        (C::Search(O::Title), Full),
        (C::Search(O::Body), Full),
        (C::Search(O::From), Full),
        (C::Search(O::To), Full),
        (C::Search(O::Cc), Full),
        (C::Search(O::Bcc), Full),
        (C::Search(O::With), Full),
        (C::Search(O::IsRead), Full),
        (C::Search(O::IsFlagged), Full),
        (C::Search(O::IsAnswered), Full),
        (C::Search(O::IsDraft), Full),
        (C::Search(O::Tag), Full),
        (C::Search(O::HasAttachment), Full),
        (C::Search(O::Date), Full),
        (C::Search(O::DateInstant), Full),
        (C::Search(O::Mid), Full),
        (C::Search(O::SortNewestFirst), Full),
        (C::Search(O::SortOldestFirst), Full),
        (C::Search(O::SortTitle), Full),
        (C::Search(O::SortSender), Full),
        (
            C::Search(O::SortRelevance),
            Not("no ranking without a local index"),
        ),
        (C::EnvelopeSearch, Full),
        (C::MessageAdd, Full),
        (C::MessageCopy, Full),
        (C::MessageRemove, Full),
        (
            C::MessageTrash,
            Partial("trash found by `mailbox.alias.trash` alone"),
        ),
        (C::FlagsAnswered, Full),
        (C::FlagsDraft, Full),
        (C::MailboxCreate, Full),
        (C::MailboxRename, Full),
        (
            C::MailboxDelete,
            Partial("refused while it holds other mailboxes"),
        ),
        (C::FlagsImportant, Partial(KEYWORD)),
        (C::FlagsJunk, Partial(KEYWORD)),
        (C::Vacation, Not("the auto-reply lives on the provider")),
    ];

    /// The keyword flags served only with the dovecot-keywords file on.
    fn support(&self, capability: C) -> Option<PimSupport> {
        match capability {
            C::FlagsImportant | C::FlagsJunk if !self.options.dovecot_keywords => {
                Some(Not(KEYWORD))
            }
            capability => pim_capability_support(Self::CAPABILITIES, capability),
        }
    }
}

/// No session: each call reads the store anew.
impl PimBackend for MaildirPimConfig {
    type Session = ();
}

/// Opens and closes nothing.
impl<V> PimSessionOpen<V> for MaildirPimConfig {
    async fn session_open(&self, _io: Io<V>, _secret: Option<SecretString>) -> Result<()> {
        Ok(())
    }

    async fn session_close(&self, _io: Io<V>, _session: ()) -> Result<()> {
        Ok(())
    }
}

impl<V> PimSubmit<V> for MaildirPimConfig {}

impl<V> PimVacationGet<V> for MaildirPimConfig {}

impl<V> PimVacationSet<V> for MaildirPimConfig {}

impl<V: MaildirIo> PimMailboxList<V> for MaildirPimConfig {
    /// Every Maildir under the root sorted by name, the root named after
    /// the inbox, no counts; an unreadable folder is an item error. Each
    /// alias is resolved as a mailbox argument to the path of its Maildir,
    /// one that fails to resolve left out.
    async fn mailbox_list(
        &self,
        io: Io<V>,
        _session: &mut (),
        params: &PimMailboxListParams<'_>,
    ) -> Result<PimMailboxes> {
        let store = &self.store;
        maildir_root_check(io, store).await.map_err(backend)?;
        let inbox = maildir_inbox(io, store).await.map_err(backend)?;
        let root_name = store.root_name(inbox.as_ref());
        let listing = maildir_list(io, store).await.map_err(failed)?;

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
            let text = "Cannot read the Maildir folder";
            let err = failed(folder.error).wrap(PimErrorCode::MailboxUnreadable, text);
            (Some(folder.path.to_string()), err)
        });

        let errors = errors.collect();

        let mut aliases = Vec::new();
        for alias in params.aliases {
            if let Ok(maildir) = maildir_resolve(io, store, alias).await {
                aliases.push((alias.to_string(), maildir.path().to_string()));
            }
        }

        Ok(PimMailboxes {
            mailboxes,
            errors,
            aliases,
        })
    }
}

impl<V: MaildirIo> PimMailboxCreate<V> for MaildirPimConfig {
    /// Creates the Maildir `name` at the top of the store or under
    /// `parent`, resolved as a listing names it; an existing folder is
    /// `mailbox-duplicate`. Gives its path and its name.
    async fn mailbox_create(
        &self,
        io: Io<V>,
        _session: &mut (),
        params: &PimMailboxCreateParams<'_>,
    ) -> Result<PimMailboxCreated> {
        let PimMailboxCreateParams { name, parent } = *params;
        self.level(name)?;

        let path = match parent {
            Some(parent) => {
                let parent = maildir_resolve(io, &self.store, parent).await;
                match self.store.relative_name(&parent.map_err(resolve)?) {
                    parent if parent.is_empty() => name.to_string(),
                    parent => format!("{parent}/{name}"),
                }
            }
            None => name.to_string(),
        };
        self.vacant(io, &path).await?;

        let created = maildir_create(io, &self.store, &MaildirPath::from(path.as_str())).await;
        created.map_err(failed)?;
        let maildir = maildir_resolve(io, &self.store, &path).await;
        Ok(PimMailboxCreated {
            id: Some(maildir.map_err(resolve)?.path().to_string()),
            name: path,
        })
    }
}

impl<V: MaildirIo> PimMailboxRename<V> for MaildirPimConfig {
    /// Renames the last level of the Maildir the name resolves to, the
    /// root and an existing target refused. Gives its new path and name.
    async fn mailbox_rename(
        &self,
        io: Io<V>,
        _session: &mut (),
        params: &PimMailboxRenameParams<'_>,
    ) -> Result<PimMailboxRenamed> {
        let PimMailboxRenameParams { mailbox, name } = *params;
        self.level(name)?;
        let maildir = maildir_resolve(io, &self.store, mailbox).await;
        let maildir = maildir.map_err(resolve)?;
        self.refuse_root(io, &maildir, "rename").await?;

        let from = self.store.relative_name(&maildir);
        let to = match from.rsplit_once('/') {
            Some((parent, _)) => format!("{parent}/{name}"),
            None => name.to_string(),
        };

        let target = self.store.resolve(&MaildirPath::from(to.as_str()));
        if io.path_meta(target.as_str()).await.is_ok() {
            let text = format!("Cannot rename Maildir `{from}` to `{to}`: `{to}` already exists");
            return Err(backend(text));
        }

        let (from, to) = (MaildirPath::from(from), MaildirPath::from(to));
        let renamed = maildir_rename(io, &self.store, &from, &to).await;
        renamed.map_err(failed)?;
        let renamed = maildir_resolve(io, &self.store, to.as_str()).await;
        let renamed = renamed.map_err(resolve)?;
        Ok(PimMailboxRenamed {
            id: Some(renamed.path().to_string()),
            name: to.to_string(),
        })
    }
}

impl<V: MaildirIo> PimMailboxDelete<V> for MaildirPimConfig {
    /// Deletes the Maildir the name resolves to with its messages, the
    /// root refused, and one holding other Maildirs or any directory but
    /// `cur`, `new` and `tmp`, which removal would take, naming them.
    async fn mailbox_delete(
        &self,
        io: Io<V>,
        _session: &mut (),
        params: &PimMailboxDeleteParams<'_>,
    ) -> Result<PimMailboxDeleted> {
        let maildir = maildir_resolve(io, &self.store, params.mailbox).await;
        let maildir = maildir.map_err(resolve)?;
        self.refuse_root(io, &maildir, "delete").await?;

        let name = self.store.relative_name(&maildir);
        let prefix = format!("{name}/");
        let listing = maildir_list(io, &self.store).await.map_err(failed)?;
        let listed = listing.maildirs.iter();
        let listed = listed.map(|maildir| self.store.relative_name(maildir));
        let mut children = Vec::from_iter(listed.filter(|child| child.starts_with(&prefix)));

        let entries = io.dir_read(maildir.path().as_str()).await.map_err(failed)?;
        for entry in entries {
            let child = format!("{name}/{}", entry.name);
            let subdir = matches!(entry.name.as_str(), "cur" | "new" | "tmp");
            if entry.kind == FsKind::Dir && !subdir && !children.contains(&child) {
                children.push(child);
            }
        }

        if !children.is_empty() {
            children.sort();
            return Err(pim_mailbox_holds("Maildir", &name, &children));
        }

        let deleted = maildir_delete(io, &self.store, &MaildirPath::from(name.as_str())).await;
        deleted.map_err(failed)?;
        Ok(PimMailboxDeleted {
            id: maildir.path().to_string(),
        })
    }
}

/// Whether a message, its raw bytes and its flags, is a hit of `filter`,
/// every message without one, read as io-pimdir's mail matcher reads it.
fn hit(filter: Option<&PimSearchFilter>, raw: &[u8], flags: &[PimFlag]) -> bool {
    filter.is_none_or(|filter| {
        let mail = PimdirMail::read(raw, pim_search_flags(flags));
        pim_search_hit(filter, &mail)
    })
}

impl<V: MaildirIo> PimEnvelopeList<V> for MaildirPimConfig {
    /// Every message file read, 64 at a time, sorted by `Date:` most
    /// recent first (undated last, ties in path order), paged in memory,
    /// the total counting every file. An unreadable file then one holding
    /// no header field are item errors of the first page. Every envelope
    /// tells whether its message holds an attachment.
    async fn envelope_list(
        &self,
        io: Io<V>,
        _session: &mut (),
        params: &PimEnvelopeListParams<'_>,
    ) -> Result<PimEnvelopes> {
        let (mailbox, page, size) = (params.mailbox, params.page, params.size);
        let (mut envelopes, errors, total) = self.envelopes(io, mailbox, None, page).await?;
        pim_envelopes_sort(&mut envelopes, None);
        let (envelopes, more) = pim_envelopes_page(envelopes, page, size);
        Ok(PimEnvelopes {
            envelopes,
            more,
            total: Some(total),
            errors,
        })
    }
}

impl<V: MaildirIo> PimEnvelopeSearch<V> for MaildirPimConfig {
    /// The envelopes [`PimEnvelopeList`] reads, those of the messages the
    /// search's filter keeps, evaluated by io-pimdir's mail matcher
    /// ([`pim_search_hit`]), sorted in the search's order, paged in memory,
    /// no total.
    async fn envelope_search(
        &self,
        io: Io<V>,
        _session: &mut (),
        params: &PimEnvelopeSearchParams<'_>,
    ) -> Result<PimEnvelopes> {
        let PimEnvelopeSearchParams {
            mailbox,
            search,
            page,
            size,
            ..
        } = *params;
        let filter = search.filter;
        let (mut envelopes, errors, _) = self.envelopes(io, mailbox, filter, page).await?;
        pim_envelopes_sort(&mut envelopes, search.sort);
        let (envelopes, more) = pim_envelopes_page(envelopes, page, size);
        Ok(PimEnvelopes {
            envelopes,
            more,
            total: None,
            errors,
        })
    }
}

impl MaildirPimConfig {
    /// The envelope of every message file of the Maildir the name resolves
    /// to `filter` keeps, every one without, read 64 at a time; the error of
    /// each unreadable file then each holding no header field, on the first
    /// page only; and how many files the Maildir holds.
    async fn envelopes<V: MaildirIo>(
        &self,
        io: Io<V>,
        mailbox: &str,
        filter: Option<&PimSearchFilter>,
        page: u32,
    ) -> Result<(Vec<PimEnvelope>, Vec<(Option<String>, PimError)>, u64)> {
        let maildir = maildir_resolve(io, &self.store, mailbox).await;
        let maildir = maildir.map_err(resolve)?;
        let entries = maildir_entry_list(io, &maildir).await;
        let entries = Vec::from_iter(entries.map_err(failed)?);
        let (mut envelopes, mut errors, mut headerless) = (Vec::new(), Vec::new(), Vec::new());

        for chunk in entries.chunks(64) {
            let read = maildir_entry_read_readable(io, &maildir, chunk, &self.options).await;
            let read = read.map_err(failed)?;

            for entry in read.entries {
                let id = entry.id().unwrap_or_default().to_string();
                let Some(envelope) = pim_envelope(entry.contents()) else {
                    headerless.push(id);
                    continue;
                };
                let flags = pim_flags(entry.flags().iter().map(flag));
                if hit(filter, &entry.contents, &flags) {
                    envelopes.push(PimEnvelope {
                        id,
                        flags,
                        ..envelope
                    });
                }
            }

            for unreadable in read.unreadable {
                let text = "Cannot read the message file";
                let err = failed(unreadable.error).wrap(PimErrorCode::MessageUnreadable, text);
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

        Ok((envelopes, errors, entries.len() as u64))
    }
}

impl<V: MaildirIo> PimMessageGet<V> for MaildirPimConfig {
    /// Reads the entry of the Maildir the name resolves to, its flags from
    /// its file name, a keyword kept as the options say. With `seen`, the
    /// seen letter added as [`PimFlagWrite`] adds it.
    async fn message_get(
        &self,
        io: Io<V>,
        session: &mut (),
        params: &PimMessageGetParams<'_>,
    ) -> Result<PimMessage> {
        let PimMessageGetParams { mailbox, id, seen } = *params;
        let maildir = maildir_resolve(io, &self.store, mailbox).await;
        let maildir = maildir.map_err(resolve)?;
        let entry = match maildir_entry_get(io, &maildir, id, &self.options).await {
            Ok(entry) => entry,
            Err(MaildirEntryGetError::Locate(MaildirEntryLocateError::NotFound(_))) => {
                let name = match self.store.relative_name(&maildir) {
                    name if name.is_empty() => {
                        let inbox = maildir_inbox(io, &self.store).await.ok().flatten();
                        self.store.root_name(inbox.as_ref()).to_string()
                    }
                    name => name.to_string(),
                };
                let text = format!("Message `{id}` not found in Maildir `{name}`");
                return Err(PimError::new(PimErrorCode::MessageNotFound, text));
            }
            Err(err) => return Err(failed(err)),
        };
        let raw = entry.contents().to_vec();
        let mut flags = Vec::from_iter(entry.flags().iter().map(flag));

        if seen {
            let seen = PimFlag::from_iana(PimFlagIana::Seen);
            let seen = [seen];
            let write = PimFlagWriteParams {
                mailbox,
                ids: &[id],
                flags: &seen,
                op: PimFlagOp::Add,
            };
            self.flag_write(io, session, &write).await?;
            flags.extend(seen);
        }

        let flags = pim_flags(flags);
        Ok(PimMessage { raw, flags })
    }
}

impl<V: MaildirIo> PimMessageAdd<V> for MaildirPimConfig {
    /// Delivers the message to `cur/` of the Maildir the name resolves to,
    /// its flags in its file name, a keyword kept as the options say; its
    /// id the unique name it got.
    async fn message_add(
        &self,
        io: Io<V>,
        _session: &mut (),
        params: &PimMessageAddParams<'_>,
    ) -> Result<PimMessageAdded> {
        let maildir = maildir_resolve(io, &self.store, params.mailbox).await;
        let maildir = maildir.map_err(resolve)?;
        let flags = params.flags.iter().map(maildir_flag).collect();
        let contents = params.message.to_vec();
        let cur = MaildirSubdir::Cur;
        let store = maildir_entry_store(io, &maildir, cur, &flags, contents, &self.options);
        let id = Some(store.await.map_err(failed)?.id);
        Ok(PimMessageAdded { id })
    }
}

impl<V: MaildirIo> PimFlagWrite<V> for MaildirPimConfig {
    /// Adds, removes or sets `flags` in the file name of each entry of
    /// `ids` the Maildir the name resolves to holds, a keyword kept as the
    /// options say, every id located before any write; an entry two ids
    /// name is written and counted once. Each flag is spelled as given.
    async fn flag_write(
        &self,
        io: Io<V>,
        _session: &mut (),
        params: &PimFlagWriteParams<'_>,
    ) -> Result<PimFlagged> {
        let PimFlagWriteParams {
            mailbox,
            ids,
            flags,
            op,
        } = *params;
        let maildir = maildir_resolve(io, &self.store, mailbox).await;
        let maildir = maildir.map_err(resolve)?;
        let spellings = pim_flag_spellings(flags);
        let flags = flags.iter().map(maildir_flag).collect();
        let (found, errors) = found(io, &maildir, ids).await?;

        for id in &found {
            let opts = &self.options;
            let written = match op {
                PimFlagOp::Add => maildir_flags_add(io, &maildir, id, &flags, opts)
                    .await
                    .map_err(failed),
                PimFlagOp::Remove => maildir_flags_remove(io, &maildir, id, &flags, opts)
                    .await
                    .map_err(failed),
                PimFlagOp::Set => maildir_flags_set(io, &maildir, id, &flags, opts)
                    .await
                    .map_err(failed),
            };
            written?;
        }

        let count = found.len();
        Ok(PimFlagged {
            count,
            errors,
            spellings,
        })
    }
}

impl<V: MaildirIo> PimMessageCopy<V> for MaildirPimConfig {
    /// Copies each entry of `ids` the Maildir `from` resolves to holds into
    /// the one `to` resolves to, under a new name, every id located before
    /// the first copy.
    async fn message_copy(
        &self,
        io: Io<V>,
        _session: &mut (),
        params: &PimMessageCopyParams<'_>,
    ) -> Result<PimMessagesDone> {
        let PimMessageCopyParams { from, to, ids } = *params;
        let (source, target, (found, errors)) = self.located(io, from, to, ids).await?;

        for id in &found {
            let copy = maildir_entry_copy(io, id, &source, &target, None, &self.options);
            copy.await.map_err(failed)?;
        }

        let count = found.len();
        Ok(PimMessagesDone { count, errors })
    }
}

impl<V: MaildirIo> PimMessageMove<V> for MaildirPimConfig {
    /// Moves each entry of `ids` the Maildir `from` resolves to holds into
    /// the one `to` resolves to, every id located before the first move;
    /// nothing moves within one Maildir, the ids kept.
    async fn message_move(
        &self,
        io: Io<V>,
        _session: &mut (),
        params: &PimMessageCopyParams<'_>,
    ) -> Result<PimMessagesDone> {
        let PimMessageCopyParams { from, to, ids } = *params;
        let (source, target, (found, errors)) = self.located(io, from, to, ids).await?;

        if source.path() != target.path() {
            for id in &found {
                let moved = maildir_entry_move(io, id, &source, &target, None, &self.options);
                moved.await.map_err(failed)?;
            }
        }

        let count = found.len();
        Ok(PimMessagesDone { count, errors })
    }
}

impl<V: MaildirIo> PimMessageTrash<V> for MaildirPimConfig {
    /// None: a Maildir marks no trash.
    async fn mailbox_trash(&self, _io: Io<V>, _session: &mut ()) -> Result<Option<String>> {
        Ok(None)
    }

    /// The path of the Maildir the name resolves to, as the listing names
    /// it.
    async fn mailbox_resolve(&self, io: Io<V>, _session: &mut (), mailbox: &str) -> Result<String> {
        let maildir = maildir_resolve(io, &self.store, mailbox).await;
        Ok(maildir.map_err(resolve)?.path().to_string())
    }

    /// Unlinks each entry of `ids` the Maildir holds, every id located
    /// before the first removal.
    async fn message_expunge(
        &self,
        io: Io<V>,
        _session: &mut (),
        mailbox: &str,
        ids: &[&str],
    ) -> Result<PimMessagesDeleted> {
        let maildir = maildir_resolve(io, &self.store, mailbox).await;
        let maildir = maildir.map_err(resolve)?;
        let (found, errors) = found(io, &maildir, ids).await?;

        for id in &found {
            maildir_entry_delete(io, &maildir, id)
                .await
                .map_err(failed)?;
        }

        Ok(PimMessagesDeleted {
            deletion: PimDeletion::Removed,
            count: found.len(),
            errors,
        })
    }
}

/// The ids of `ids` the Maildir holds, each entry once, every id located
/// before the first write, beside the error of each unknown id, each once.
async fn found<'a, V: MaildirIo>(
    io: Io<V>,
    maildir: &Maildir,
    ids: &[&'a str],
) -> Result<Found<'a>> {
    let located = maildir_entry_locate_many(io, maildir, ids).await;
    let located = located.map_err(failed)?;
    let (mut paths, mut found, mut errors) = (Vec::new(), Vec::new(), Vec::new());
    let mut unknown = Vec::new();

    for id in ids {
        match located.get(*id) {
            Some(entry) if !paths.contains(&&entry.path) => {
                paths.push(&entry.path);
                found.push(*id);
            }
            Some(_) => {}
            None if !unknown.contains(id) => {
                unknown.push(*id);
                errors.push(pim_message_missing(id));
            }
            None => {}
        }
    }

    Ok((found, errors))
}

/// The Maildir letter of a flag, else its keyword as spelled.
fn maildir_flag(flag: &PimFlag) -> MaildirFlag {
    match flag.iana {
        Some(PimFlagIana::Seen) => MaildirFlag::Seen,
        Some(PimFlagIana::Answered) => MaildirFlag::Replied,
        Some(PimFlagIana::Flagged) => MaildirFlag::Flagged,
        Some(PimFlagIana::Draft) => MaildirFlag::Draft,
        Some(PimFlagIana::Deleted) => MaildirFlag::Trashed,
        Some(PimFlagIana::Forwarded) => MaildirFlag::Passed,
        _ => MaildirFlag::Keyword(flag.raw.clone()),
    }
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

#[cfg(test)]
mod tests {
    use alloc::{string::String, vec::Vec};

    use io_pim::mail::flag::PimFlag;

    use crate::flag::MaildirFlag;

    use io_pim::capability::{PimCapabilities, PimCapability, PimSupport};

    use crate::{options::MaildirOptions, store::MaildirStore};

    use super::{MaildirPimConfig, flag, hit, maildir_flag};

    /// The keyword flags are served only with the dovecot-keywords file on.
    #[test]
    fn a_keyword_flag_is_served_with_the_dovecot_keywords_file_only() {
        let mut config = MaildirPimConfig {
            store: MaildirStore::default(),
            options: MaildirOptions::default(),
        };
        let important = config.support(PimCapability::FlagsImportant);
        assert!(important.is_some_and(|support| !support.is_served()));
        config.options.dovecot_keywords = true;
        let junk = config.support(PimCapability::FlagsJunk);
        assert!(matches!(junk, Some(PimSupport::Partial(_))));
    }

    /// `\Deleted` is the trashed letter, `$Forwarded` the passed one; any
    /// other keyword is kept as spelled both ways, a letter read back in
    /// its canonical spelling.
    #[test]
    fn a_flag_is_a_maildir_letter_else_a_keyword_as_spelled() {
        let letters = [
            "\\seen",
            "\\Answered",
            "\\Flagged",
            "\\Draft",
            "\\Deleted",
            "forwarded",
        ];
        let letters = Vec::from_iter(letters.map(|raw| maildir_flag(&PimFlag::from_raw(raw))));
        use MaildirFlag::*;
        assert_eq!(
            vec![Seen, Replied, Flagged, Draft, Trashed, Passed],
            letters
        );

        let junk = maildir_flag(&PimFlag::from_raw("junk"));
        assert_eq!(Keyword(String::from("junk")), junk);
        assert_eq!("junk", flag(&junk).raw);
        assert_eq!("$Forwarded", flag(&Passed).raw);
        assert_eq!("Work", flag(&Keyword(String::from("Work"))).raw);
    }

    /// A search keeps every message without a filter, else the hits of
    /// io-pimdir's matcher, a letter read in its keyword's canonical
    /// spelling.
    #[test]
    fn a_search_keeps_the_hits_of_its_filter() {
        use io_pim::mail::search::{PimSearchFilter as Q, PimSearchText};

        let raw = b"From: alice@example.org\r\nSubject: Weekly report\r\n\r\ndesk\r\n";
        let seen = [flag(&MaildirFlag::Seen)];
        let word = |text: &str| PimSearchText {
            text: text.into(),
            phrase: false,
            prefix: false,
        };

        assert!(hit(None, raw, &[]));
        assert!(hit(Some(&Q::Subject(word("report"))), raw, &[]));
        assert!(!hit(Some(&Q::Subject(word("desk"))), raw, &[]));
        let read = Q::Flag(PimFlag::from_raw("\\Seen"));
        assert!(hit(Some(&read), raw, &seen));
        assert!(!hit(Some(&read), raw, &[]));
    }
}
