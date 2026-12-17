//! # PIM
//!
//! Maildir as a backend of io-pim's contract: [`MaildirPimBackend`] lists
//! the Maildirs of a store and the envelopes of one, searches them, reads
//! a message and
//! delivers one to a Maildir, writes the flags of its entries, copies,
//! moves and deletes them, over the filesystem requests of the library,
//! no session kept.
//!
//! It declares what it serves, each capability with its level and its
//! note (io-pim's `PimCapabilities`), the others answered `Unsupported`.

use core::error::Error;

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

use io_free::{io::Io, vocab::Yields};
use io_fs::{FsAsk, path::FsKind};
use io_pim::{
    capability::{
        PimCapabilities, PimCapability as C, PimSearchOption as O,
        PimSupport::{self, Full, None as Not, Partial},
    },
    error::{PimError, PimErrorCode, Result},
    mail::{
        envelope::{PimEnvelope, PimEnvelopeList, PimEnvelopes, pim_envelope, pim_envelopes_page},
        flag::{PimFlag, PimFlagIana, PimFlagOp, PimFlagWrite, PimFlagged, pim_flags},
        mailbox::{
            PimMailbox, PimMailboxCreate, PimMailboxDelete, PimMailboxList, PimMailboxRename,
            PimMailboxRole, PimMailboxes, pim_mailbox_duplicate, pim_mailbox_holds,
            pim_mailbox_level,
        },
        message::{
            PimDeletion, PimMessage, PimMessageAdd, PimMessageCopy, PimMessageGet, PimMessageMove,
            PimMessageTrash, PimMessagesDeleted, PimMessagesDone, PimSubmit, pim_message_missing,
        },
        search::{
            PimEnvelopeSearch, PimSearch, PimSearchMatch, PimSearchMatchParams, pim_envelopes_sort,
        },
        vacation::{PimVacationGet, PimVacationSet},
    },
    session::PimSession,
};

use crate::{
    coroutine::MaildirIo,
    entry::{
        MaildirUnique,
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
const KEYWORD: &str = "a keyword, kept only with `maildir.keywords.dovecot` on, in the dovecot-keywords file, which other readers may not see";

/// The Maildir backend: a store and how its entries read (the custom
/// keywords), no session.
pub struct MaildirPimBackend {
    /// The store holding the Maildirs.
    pub store: MaildirStore,
    /// How the entries read.
    pub options: MaildirOptions,
}

impl MaildirPimBackend {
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
impl PimCapabilities for MaildirPimBackend {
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
            Not("no ranking without an index; a pimdir store's index ranks"),
        ),
        (C::EnvelopeSearch, Full),
        (C::MessageAdd, Full),
        (C::MessageCopy, Full),
        (C::MessageRemove, Full),
        (
            C::MessageTrash,
            Partial(
                "finds the trash through `mailbox.alias.trash` alone, the backend marking none",
            ),
        ),
        (C::FlagsAnswered, Full),
        (C::FlagsDraft, Full),
        (C::MailboxCreate, Full),
        (C::MailboxRename, Full),
        (
            C::MailboxDelete,
            Partial(
                "a mailbox holding others is refused, naming them, rather than deleted with them",
            ),
        ),
        (C::FlagsImportant, Partial(KEYWORD)),
        (C::FlagsJunk, Partial(KEYWORD)),
        (
            C::Vacation,
            Not("the auto-reply lives on the provider; configure its JMAP or Gmail block"),
        ),
    ];
}

/// Stateless: each call reads the store anew.
impl<V> PimSession<V> for MaildirPimBackend {}

impl<V> PimSubmit<V> for MaildirPimBackend {}

impl<V> PimVacationGet<V> for MaildirPimBackend {}

impl<V> PimVacationSet<V> for MaildirPimBackend {}

impl<V: MaildirIo> PimMailboxList<V> for MaildirPimBackend {
    /// Every Maildir under the root sorted by name, the root named after
    /// the inbox, no counts; an unreadable folder is an item error.
    async fn mailbox_list(&mut self, io: Io<V>, _counts: bool) -> Result<PimMailboxes> {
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
            let err = backend(folder.error).wrap(PimErrorCode::MailboxUnreadable, text);
            (Some(folder.path.to_string()), err)
        });

        let errors = errors.collect();
        Ok(PimMailboxes { mailboxes, errors })
    }
}

impl<V: MaildirIo> PimMailboxCreate<V> for MaildirPimBackend {
    /// Creates the Maildir `name` at the top of the store or under
    /// `parent`, resolved as a listing names it; an existing folder is
    /// `mailbox-duplicate`. Gives its path and its name.
    async fn mailbox_create(
        &mut self,
        io: Io<V>,
        name: &str,
        parent: Option<&str>,
    ) -> Result<(Option<String>, String)> {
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
        Ok((Some(maildir.map_err(resolve)?.path().to_string()), path))
    }
}

impl<V: MaildirIo> PimMailboxRename<V> for MaildirPimBackend {
    /// Renames the last level of the Maildir the name resolves to, the
    /// root and an existing target refused. Gives its new path and name.
    async fn mailbox_rename(
        &mut self,
        io: Io<V>,
        mailbox: &str,
        name: &str,
    ) -> Result<(Option<String>, String)> {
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
        Ok((Some(renamed.path().to_string()), to.to_string()))
    }
}

impl<V: MaildirIo> PimMailboxDelete<V> for MaildirPimBackend {
    /// Deletes the Maildir the name resolves to with its messages, the
    /// root refused, and one holding other Maildirs or any directory but
    /// `cur`, `new` and `tmp`, which removal would take, naming them.
    async fn mailbox_delete(&mut self, io: Io<V>, mailbox: &str) -> Result<String> {
        let maildir = maildir_resolve(io, &self.store, mailbox).await;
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
        Ok(maildir.path().to_string())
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
        let every = async |_, _: &[PimFlag]| true;
        let (mut envelopes, errors, total) = self.envelopes(io, mailbox, every, page).await?;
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

impl<V: MaildirIo + Yields<PimSearchMatch>> PimEnvelopeSearch<V> for MaildirPimBackend {
    /// The envelopes [`PimEnvelopeList`] reads, those of the messages the
    /// host tells a hit ([`PimSearchMatch`]), sorted in the search's order,
    /// paged in memory, no total.
    async fn envelope_search(
        &mut self,
        io: Io<V>,
        mailbox: &str,
        search: &PimSearch<'_>,
        page: u32,
        size: Option<u32>,
        _attachment: bool,
    ) -> Result<PimEnvelopes> {
        let hit = async |raw, flags: &[PimFlag]| {
            let ask = PimSearchMatchParams {
                raw,
                flags: flags.to_vec(),
            };
            io.r#yield::<PimSearchMatch, _, _>(ask, |hit| hit).await
        };
        let (mut envelopes, errors, _) = self.envelopes(io, mailbox, hit, page).await?;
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

impl MaildirPimBackend {
    /// The envelope of every message file of the Maildir the name resolves
    /// to `keep` keeps, given its raw message and its flags, read 64 at a
    /// time; the error of each unreadable file then each holding no header
    /// field, on the first page only; and how many files the Maildir holds.
    async fn envelopes<V: MaildirIo>(
        &self,
        io: Io<V>,
        mailbox: &str,
        mut keep: impl AsyncFnMut(Vec<u8>, &[PimFlag]) -> bool,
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
                if keep(entry.contents, &flags).await {
                    envelopes.push(PimEnvelope {
                        id,
                        flags,
                        ..envelope
                    });
                }
            }

            for unreadable in read.unreadable {
                let text = "Cannot read the message file";
                let err = backend(unreadable.error).wrap(PimErrorCode::MessageUnreadable, text);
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

impl<V: MaildirIo> PimMessageGet<V> for MaildirPimBackend {
    /// Reads the entry of the Maildir the name resolves to, its flags from
    /// its file name, a keyword kept as the options say. With `seen`, the
    /// seen letter added as [`PimFlagWrite`] adds it.
    async fn message_get(
        &mut self,
        io: Io<V>,
        mailbox: &str,
        id: &str,
        seen: bool,
    ) -> Result<PimMessage> {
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
            self.flag_write(io, mailbox, &[id], &seen, PimFlagOp::Add)
                .await?;
            flags.extend(seen);
        }

        let flags = pim_flags(flags);
        Ok(PimMessage { raw, flags })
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
        let flags = flags.iter().map(maildir_flag).collect();
        let (cur, unique) = (MaildirSubdir::Cur, MaildirUnique::draw());
        let contents = message.to_vec();
        let store =
            maildir_entry_store(io, &maildir, cur, &flags, contents, &self.options, &unique);
        Ok(Some(store.await.map_err(failed)?.id))
    }
}

impl<V: MaildirIo> PimFlagWrite<V> for MaildirPimBackend {
    /// Adds, removes or sets `flags` in the file name of each entry of
    /// `ids` the Maildir the name resolves to holds, a keyword kept as the
    /// options say, every id located before any write; an entry two ids
    /// name is written and counted once.
    async fn flag_write(
        &mut self,
        io: Io<V>,
        mailbox: &str,
        ids: &[&str],
        flags: &[PimFlag],
        op: PimFlagOp,
    ) -> Result<PimFlagged> {
        let maildir = maildir_resolve(io, &self.store, mailbox).await;
        let maildir = maildir.map_err(resolve)?;
        let flags = flags.iter().map(maildir_flag).collect();
        let (found, errors) = found(io, &maildir, ids).await?;

        for id in &found {
            let (opts, unique) = (&self.options, MaildirUnique::draw());
            let written = match op {
                PimFlagOp::Add => maildir_flags_add(io, &maildir, id, &flags, opts, &unique)
                    .await
                    .map_err(failed),
                PimFlagOp::Remove => maildir_flags_remove(io, &maildir, id, &flags, opts)
                    .await
                    .map_err(failed),
                PimFlagOp::Set => maildir_flags_set(io, &maildir, id, &flags, opts, &unique)
                    .await
                    .map_err(failed),
            };
            written?;
        }

        let count = found.len();
        Ok(PimFlagged { count, errors })
    }
}

impl<V: MaildirIo> PimMessageCopy<V> for MaildirPimBackend {
    /// Copies each entry of `ids` the Maildir `from` resolves to holds into
    /// the one `to` resolves to, under a new name, every id located before
    /// the first copy.
    async fn message_copy(
        &mut self,
        io: Io<V>,
        from: &str,
        to: &str,
        ids: &[&str],
    ) -> Result<PimMessagesDone> {
        let (source, target, (found, errors)) = self.located(io, from, to, ids).await?;

        for id in &found {
            let (opts, unique) = (&self.options, MaildirUnique::draw());
            let copy = maildir_entry_copy(io, id, &source, &target, None, opts, &unique);
            copy.await.map_err(failed)?;
        }

        let count = found.len();
        Ok(PimMessagesDone { count, errors })
    }
}

impl<V: MaildirIo> PimMessageMove<V> for MaildirPimBackend {
    /// Moves each entry of `ids` the Maildir `from` resolves to holds into
    /// the one `to` resolves to, every id located before the first move;
    /// nothing moves within one Maildir, the ids kept.
    async fn message_move(
        &mut self,
        io: Io<V>,
        from: &str,
        to: &str,
        ids: &[&str],
    ) -> Result<PimMessagesDone> {
        let (source, target, (found, errors)) = self.located(io, from, to, ids).await?;

        if source.path() != target.path() {
            for id in &found {
                let (opts, unique) = (&self.options, MaildirUnique::draw());
                let moved = maildir_entry_move(io, id, &source, &target, None, opts, &unique);
                moved.await.map_err(failed)?;
            }
        }

        let count = found.len();
        Ok(PimMessagesDone { count, errors })
    }
}

impl<V: MaildirIo> PimMessageTrash<V> for MaildirPimBackend {
    /// None: a Maildir marks no trash.
    async fn mailbox_trash(&mut self, _io: Io<V>) -> Result<Option<String>> {
        Ok(None)
    }

    /// The path of the Maildir the name resolves to, as the listing names
    /// it.
    async fn mailbox_resolve(&mut self, io: Io<V>, mailbox: &str) -> Result<String> {
        let maildir = maildir_resolve(io, &self.store, mailbox).await;
        Ok(maildir.map_err(resolve)?.path().to_string())
    }

    /// Unlinks each entry of `ids` the Maildir holds, every id located
    /// before the first removal.
    async fn message_expunge(
        &mut self,
        io: Io<V>,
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

    use super::{flag, maildir_flag};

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
}
