//! # Maildir client surfaces
//!
//! Two traits and one implementation of them. [`MaildirClient`] and
//! [`MaildirClientAsync`] carry the operation surface: implement `run`,
//! which pumps a coroutine against your filesystem, plus the store and
//! the unique-name inputs, and inherit every operation. `MaildirClientStd`
//! (`std` feature) is the opinionated blocking implementation, answering
//! every request with pimalaya-stream's `FsHost`.
//!
//! The traits need no `std`: an application answering the filesystem
//! its own way (an Android storage bridge, an in-memory test double)
//! builds them with the `client` feature alone.

use core::{error::Error, fmt, future::Future};

use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec::Vec,
};

use io_free::{fs::Fs, io::Io};

use crate::{
    coroutine::MaildirFsError,
    dovecot::{load::*, store::*},
    entry::{
        MaildirEntry, MaildirFullEntry, MaildirUnique, copy::*, delete::*, get::*, list::*,
        locate::*, locate_many::*, r#move::*, read::*, store::*,
    },
    flag::{MaildirFlags, add::*, remove::*, set::*},
    maildir::{Maildir, MaildirSubdir, create::*, delete::*, list::*, load::*, rename::*},
    options::MaildirOptions,
    path::MaildirPath,
    store::MaildirStore,
};

/// Errors returned by the [`MaildirClient`] and [`MaildirClientAsync`]
/// operations.
#[derive(Debug)]
pub enum MaildirClientError {
    /// The dovecot-keywords load coroutine failed.
    DovecotLoad(MaildirDovecotLoadError),
    /// The dovecot-keywords store coroutine failed.
    DovecotStore(MaildirDovecotStoreError),
    /// The flags-add coroutine failed.
    FlagsAdd(MaildirFlagsAddError),
    /// The flags-remove coroutine failed.
    FlagsRemove(MaildirFlagsRemoveError),
    /// The flags-set coroutine failed.
    FlagsSet(MaildirFlagsSetError),
    /// The Maildir-create coroutine failed.
    MaildirCreate(MaildirCreateError),
    /// The Maildir-delete coroutine failed.
    MaildirDelete(MaildirDeleteError),
    /// The Maildir-list coroutine failed.
    MaildirList(MaildirListError),
    /// The Maildir-load coroutine failed.
    MaildirLoad(MaildirLoadError),
    /// The Maildir-rename coroutine failed.
    MaildirRename(MaildirRenameError),
    /// The entry-copy coroutine failed.
    EntryCopy(MaildirEntryCopyError),
    /// The entry-delete coroutine failed.
    EntryDelete(MaildirEntryDeleteError),
    /// The entry-get coroutine failed.
    EntryGet(MaildirEntryGetError),
    /// The entry-list coroutine failed.
    EntryList(MaildirEntryListError),
    /// The entry-locate coroutine failed.
    EntryLocate(MaildirEntryLocateError),
    /// The entry-locate-many coroutine failed.
    EntryLocateMany(MaildirEntryLocateManyError),
    /// The entry-move coroutine failed.
    EntryMove(MaildirEntryMoveError),
    /// An entry-read coroutine failed.
    EntryRead(MaildirEntryReadError),
    /// The entry-store coroutine failed.
    EntryStore(MaildirEntryStoreError),
    /// A coroutine of the caller's own failed on a filesystem request.
    Fs(MaildirFsError),
    /// The implementation's own means of answering requests failed.
    Transport(Box<dyn Error + Send + Sync>),
}

impl fmt::Display for MaildirClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DovecotLoad(err) => fmt::Display::fmt(err, f),
            Self::DovecotStore(err) => fmt::Display::fmt(err, f),
            Self::FlagsAdd(err) => fmt::Display::fmt(err, f),
            Self::FlagsRemove(err) => fmt::Display::fmt(err, f),
            Self::FlagsSet(err) => fmt::Display::fmt(err, f),
            Self::MaildirCreate(err) => fmt::Display::fmt(err, f),
            Self::MaildirDelete(err) => fmt::Display::fmt(err, f),
            Self::MaildirList(err) => fmt::Display::fmt(err, f),
            Self::MaildirLoad(err) => fmt::Display::fmt(err, f),
            Self::MaildirRename(err) => fmt::Display::fmt(err, f),
            Self::EntryCopy(err) => fmt::Display::fmt(err, f),
            Self::EntryDelete(err) => fmt::Display::fmt(err, f),
            Self::EntryGet(err) => fmt::Display::fmt(err, f),
            Self::EntryList(err) => fmt::Display::fmt(err, f),
            Self::EntryLocate(err) => fmt::Display::fmt(err, f),
            Self::EntryLocateMany(err) => fmt::Display::fmt(err, f),
            Self::EntryMove(err) => fmt::Display::fmt(err, f),
            Self::EntryRead(err) => fmt::Display::fmt(err, f),
            Self::EntryStore(err) => fmt::Display::fmt(err, f),
            Self::Fs(err) => fmt::Display::fmt(err, f),
            Self::Transport(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirClientError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::DovecotLoad(err) => err.source(),
            Self::DovecotStore(err) => err.source(),
            Self::FlagsAdd(err) => err.source(),
            Self::FlagsRemove(err) => err.source(),
            Self::FlagsSet(err) => err.source(),
            Self::MaildirCreate(err) => err.source(),
            Self::MaildirDelete(err) => err.source(),
            Self::MaildirList(err) => err.source(),
            Self::MaildirLoad(err) => err.source(),
            Self::MaildirRename(err) => err.source(),
            Self::EntryCopy(err) => err.source(),
            Self::EntryDelete(err) => err.source(),
            Self::EntryGet(err) => err.source(),
            Self::EntryList(err) => err.source(),
            Self::EntryLocate(err) => err.source(),
            Self::EntryLocateMany(err) => err.source(),
            Self::EntryMove(err) => err.source(),
            Self::EntryRead(err) => err.source(),
            Self::EntryStore(err) => err.source(),
            Self::Fs(err) => err.source(),
            Self::Transport(err) => err.source(),
        }
    }
}

impl From<MaildirDovecotLoadError> for MaildirClientError {
    fn from(err: MaildirDovecotLoadError) -> Self {
        Self::DovecotLoad(err)
    }
}

impl From<MaildirDovecotStoreError> for MaildirClientError {
    fn from(err: MaildirDovecotStoreError) -> Self {
        Self::DovecotStore(err)
    }
}

impl From<MaildirFlagsAddError> for MaildirClientError {
    fn from(err: MaildirFlagsAddError) -> Self {
        Self::FlagsAdd(err)
    }
}

impl From<MaildirFlagsRemoveError> for MaildirClientError {
    fn from(err: MaildirFlagsRemoveError) -> Self {
        Self::FlagsRemove(err)
    }
}

impl From<MaildirFlagsSetError> for MaildirClientError {
    fn from(err: MaildirFlagsSetError) -> Self {
        Self::FlagsSet(err)
    }
}

impl From<MaildirCreateError> for MaildirClientError {
    fn from(err: MaildirCreateError) -> Self {
        Self::MaildirCreate(err)
    }
}

impl From<MaildirDeleteError> for MaildirClientError {
    fn from(err: MaildirDeleteError) -> Self {
        Self::MaildirDelete(err)
    }
}

impl From<MaildirListError> for MaildirClientError {
    fn from(err: MaildirListError) -> Self {
        Self::MaildirList(err)
    }
}

impl From<MaildirLoadError> for MaildirClientError {
    fn from(err: MaildirLoadError) -> Self {
        Self::MaildirLoad(err)
    }
}

impl From<MaildirRenameError> for MaildirClientError {
    fn from(err: MaildirRenameError) -> Self {
        Self::MaildirRename(err)
    }
}

impl From<MaildirEntryCopyError> for MaildirClientError {
    fn from(err: MaildirEntryCopyError) -> Self {
        Self::EntryCopy(err)
    }
}

impl From<MaildirEntryDeleteError> for MaildirClientError {
    fn from(err: MaildirEntryDeleteError) -> Self {
        Self::EntryDelete(err)
    }
}

impl From<MaildirEntryGetError> for MaildirClientError {
    fn from(err: MaildirEntryGetError) -> Self {
        Self::EntryGet(err)
    }
}

impl From<MaildirEntryListError> for MaildirClientError {
    fn from(err: MaildirEntryListError) -> Self {
        Self::EntryList(err)
    }
}

impl From<MaildirEntryLocateError> for MaildirClientError {
    fn from(err: MaildirEntryLocateError) -> Self {
        Self::EntryLocate(err)
    }
}

impl From<MaildirEntryLocateManyError> for MaildirClientError {
    fn from(err: MaildirEntryLocateManyError) -> Self {
        Self::EntryLocateMany(err)
    }
}

impl From<MaildirEntryMoveError> for MaildirClientError {
    fn from(err: MaildirEntryMoveError) -> Self {
        Self::EntryMove(err)
    }
}

impl From<MaildirEntryReadError> for MaildirClientError {
    fn from(err: MaildirEntryReadError) -> Self {
        Self::EntryRead(err)
    }
}

impl From<MaildirEntryStoreError> for MaildirClientError {
    fn from(err: MaildirEntryStoreError) -> Self {
        Self::EntryStore(err)
    }
}

impl From<MaildirFsError> for MaildirClientError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// The options of a client keeping none: no keyword, no header
/// stripped.
static NO_OPTIONS: MaildirOptions = MaildirOptions {
    dovecot_keywords: false,
    keywords_header: None,
    strip_headers: Vec::new(),
};

/// Emits the [`MaildirClient`] and [`MaildirClientAsync`] operation
/// surfaces from a single list of delegations.
///
/// Both traits carry the same one-line bodies, differing only in whether
/// they hand back a value or a future. Writing them twice is how two
/// implementations of one thing drift apart, so the list is written once
/// and expanded twice.
///
/// The invocation opens with `|store, options|`, the names its coroutine
/// expressions give the store and the options: each generated body binds
/// them to clones of `self.store()` and `self.options()` first, hygiene
/// keeping the expressions from naming `self` themselves. An operation
/// that may write a file of its own is marked `[unique]` after its output
/// type, which binds that name to `self.unique()` too.
macro_rules! maildir_client_methods {
    (
        |$store:ident, $options:ident|
        $(
            $(#[$meta:meta])*
            fn $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $out:ty $([$unique:ident])? {
                $coroutine:expr
            }
        )*
    ) => {
        /// Blocking Maildir operation surface: implement [`run`],
        /// [`store`] and [`unique`], and inherit every operation.
        ///
        /// `MaildirClientStd` (`std` feature) implements it over
        /// pimalaya-stream's `FsHost`; a caller whose filesystem is its
        /// own (a JNI storage bridge, an in-memory test double)
        /// implements the same three methods and gets the rest.
        ///
        /// The operations are coroutines over io-free's [`Fs`]
        /// vocabulary, with the store [`store`] gives, the options
        /// [`options`] gives (none by default) and, for an operation
        /// that may write a file of its own, the inputs [`unique`] draws.
        ///
        /// [`run`] takes any future, as io-free pumps them: a coroutine of
        /// another vocabulary, or a future that is no coroutine at all,
        /// compiles and panics at its first resume. The operations below
        /// run over [`Fs`] only.
        ///
        /// The trait is not dyn-compatible, because [`run`] is generic.
        ///
        /// [`run`]: Self::run
        /// [`store`]: Self::store
        /// [`options`]: Self::options
        /// [`unique`]: Self::unique
        pub trait MaildirClient {
            /// Runs a coroutine to completion, answering its filesystem
            /// requests.
            fn run<F, T, E>(&mut self, coroutine: F) -> Result<T, MaildirClientError>
            where
                F: Future<Output = Result<T, E>>,
                MaildirClientError: From<E>;

            /// The store the operations resolve mailbox names under.
            fn store(&self) -> &MaildirStore;

            /// Where the operations keep custom keywords, and which
            /// headers a read strips: nowhere and none by default.
            fn options(&self) -> &MaildirOptions {
                &NO_OPTIONS
            }

            /// Draws the inputs of the next unique name: the wall clock,
            /// the process id, a number given to no other delivery of the
            /// process, the host name.
            ///
            /// Each call must give fresh inputs: an operation given the
            /// inputs of an earlier one names its entry alike, and fails
            /// rather than replace it.
            fn unique(&mut self) -> MaildirUnique;

            $(
                $(#[$meta])*
                fn $name(&mut self, $($arg: $ty),*) -> Result<$out, MaildirClientError> {
                    #[allow(unused_variables)]
                    let $store = self.store().clone();
                    #[allow(unused_variables)]
                    let $options = self.options().clone();
                    $(let $unique = self.unique();)?
                    self.run($coroutine)
                }
            )*
        }

        /// Async Maildir operation surface: implement [`run`], [`store`]
        /// and [`unique`], and inherit every operation.
        ///
        /// The twin of [`MaildirClient`] for a caller whose filesystem
        /// answers asynchronously; the same coroutines run, only `run`
        /// awaits instead of blocking. [`run`] takes any future, and
        /// panics at its first resume on one of another vocabulary.
        ///
        /// The `Send` bounds keep every operation spawnable: a plain
        /// `async fn` in a trait cannot promise that the future it returns
        /// is `Send`, so the return types are spelled out as
        /// `impl Future<..> + Send`, with `Send` as a supertrait so
        /// `&mut Self` carries through. [`MaildirClient`] carries no such
        /// bound: a blocking call returns a value, and requiring `Send`
        /// there would exclude a client built on a thread-affine handle.
        ///
        /// [`run`]: Self::run
        /// [`store`]: Self::store
        /// [`unique`]: Self::unique
        pub trait MaildirClientAsync: Send {
            /// Runs a coroutine to completion, answering its filesystem
            /// requests.
            fn run<F, T, E>(
                &mut self,
                coroutine: F,
            ) -> impl Future<Output = Result<T, MaildirClientError>> + Send
            where
                F: Future<Output = Result<T, E>> + Send,
                T: Send,
                E: Send,
                MaildirClientError: From<E>;

            /// The store the operations resolve mailbox names under.
            fn store(&self) -> &MaildirStore;

            /// Where the operations keep custom keywords, and which
            /// headers a read strips: nowhere and none by default.
            fn options(&self) -> &MaildirOptions {
                &NO_OPTIONS
            }

            /// Draws the inputs of the next unique name: the wall clock,
            /// the process id, a number given to no other delivery of the
            /// process, the host name.
            ///
            /// Each call must give fresh inputs: an operation given the
            /// inputs of an earlier one names its entry alike, and fails
            /// rather than replace it.
            fn unique(&mut self) -> MaildirUnique;

            $(
                $(#[$meta])*
                fn $name(
                    &mut self,
                    $($arg: $ty),*
                ) -> impl Future<Output = Result<$out, MaildirClientError>> + Send {
                    #[allow(unused_variables)]
                    let $store = self.store().clone();
                    #[allow(unused_variables)]
                    let $options = self.options().clone();
                    $(let $unique = self.unique();)?
                    async move { self.run($coroutine).await }
                }
            )*
        }
    };
}

/// The vocabulary token every client operation runs with.
pub const IO: Io<Fs> = Io::new();

maildir_client_methods! {
    |store, options|

    /// Loads the `dovecot-keywords` slot table of `maildir`.
    fn dovecot_load(maildir: &Maildir) -> BTreeMap<char, String> {
        maildir_dovecot_load(IO, maildir)
    }

    /// Stores `table` as the `dovecot-keywords` slot table of `maildir`.
    fn dovecot_store(maildir: &Maildir, table: &BTreeMap<char, String>) -> () [unique] {
        maildir_dovecot_store(IO, maildir, table, &unique)
    }

    /// Creates the Maildir named `name` in the store, with its cur, new
    /// and tmp subdirectories.
    fn maildir_create(name: &str) -> () {
        maildir_create(IO, &store, &MaildirPath::from(name))
    }

    /// Deletes the Maildir named `name` in the store, with all it holds.
    fn maildir_delete(name: &str) -> () {
        maildir_delete(IO, &store, &MaildirPath::from(name))
    }

    /// Lists every Maildir of the store, and the folders that could not
    /// be read.
    fn maildir_list() -> MaildirListing {
        maildir_list(IO, &store)
    }

    /// Opens the existing Maildir named `name` in the store.
    fn maildir_load(name: &str) -> Maildir {
        maildir_load(IO, &store, &MaildirPath::from(name))
    }

    /// Renames the Maildir named `from` in the store to `to`.
    fn maildir_rename(from: &str, to: &str) -> () {
        maildir_rename(IO, &store, &MaildirPath::from(from), &MaildirPath::from(to))
    }

    /// Adds `flags` to the entry `id` of `maildir`, keywords kept as the
    /// options say.
    fn flags_add(maildir: &Maildir, id: &str, flags: &MaildirFlags) -> () [unique] {
        maildir_flags_add(IO, maildir, id, flags, &options, &unique)
    }

    /// Removes `flags` from the entry `id` of `maildir`, keywords looked
    /// up as the options say.
    fn flags_remove(maildir: &Maildir, id: &str, flags: &MaildirFlags) -> () {
        maildir_flags_remove(IO, maildir, id, flags, &options)
    }

    /// Replaces the flags of the entry `id` of `maildir` by `flags`,
    /// keywords kept as the options say.
    fn flags_set(maildir: &Maildir, id: &str, flags: &MaildirFlags) -> () [unique] {
        maildir_flags_set(IO, maildir, id, flags, &options, &unique)
    }

    /// Locates the entry `id` of `maildir`.
    fn entry_locate(maildir: &Maildir, id: &str) -> MaildirEntryLocateOutput {
        maildir_entry_locate(IO, maildir, id)
    }

    /// Locates the entries `ids` of `maildir` from one read of each
    /// subdirectory, the ids naming no entry left out.
    fn entry_locate_many(
        maildir: &Maildir,
        ids: &[&str],
    ) -> BTreeMap<String, MaildirEntryLocateOutput> {
        maildir_entry_locate_many(IO, maildir, ids)
    }

    /// Reads the entry `id` of `maildir`, keywords resolved as the
    /// options say.
    fn entry_get(maildir: &Maildir, id: &str) -> MaildirFullEntry {
        maildir_entry_get(IO, maildir, id, &options)
    }

    /// Removes the file of the entry `id` of `maildir`.
    fn entry_delete(maildir: &Maildir, id: &str) -> () {
        maildir_entry_delete(IO, maildir, id)
    }

    /// Lists the entries of `maildir`, bodies not read.
    fn entry_list(maildir: &Maildir) -> BTreeSet<MaildirEntry> {
        maildir_entry_list(IO, maildir)
    }

    /// Reads `entry`, listed from `maildir`, headers stripped and
    /// keywords resolved as the options say.
    fn entry_read(maildir: &Maildir, entry: &MaildirEntry) -> MaildirFullEntry {
        maildir_entry_read(IO, maildir, entry, &options)
    }

    /// Reads `entries`, listed from `maildir`; the first that cannot be
    /// read fails them all.
    fn entry_read_many(
        maildir: &Maildir,
        entries: &[MaildirEntry],
    ) -> BTreeSet<MaildirFullEntry> {
        maildir_entry_read_many(IO, maildir, entries, &options)
    }

    /// Reads `entries`, listed from `maildir`, returning the ones that
    /// cannot be read beside the others.
    fn entry_read_readable(
        maildir: &Maildir,
        entries: &[MaildirEntry],
    ) -> MaildirEntriesRead {
        maildir_entry_read_readable(IO, maildir, entries, &options)
    }

    /// Stores `contents` as a new entry of `maildir` under `subdir`,
    /// keywords kept as the options say.
    fn entry_store(
        maildir: &Maildir,
        subdir: MaildirSubdir,
        flags: &MaildirFlags,
        contents: Vec<u8>,
    ) -> MaildirEntryStoreOutput [unique] {
        maildir_entry_store(IO, maildir, subdir, flags, contents, &options, &unique)
    }

    /// Copies the entry `id` of `source` into `target`, returning the id
    /// the copy got; `None` target_subdir keeps the source subdir.
    fn entry_copy(
        id: &str,
        source: &Maildir,
        target: &Maildir,
        target_subdir: Option<MaildirSubdir>,
    ) -> String [unique] {
        maildir_entry_copy(IO, id, source, target, target_subdir, &options, &unique)
    }

    /// Moves the entry `id` of `source` into `target`, returning the id
    /// the moved entry got; `None` target_subdir keeps the source subdir.
    fn entry_move(
        id: &str,
        source: &Maildir,
        target: &Maildir,
        target_subdir: Option<MaildirSubdir>,
    ) -> String [unique] {
        maildir_entry_move(IO, id, source, target, target_subdir, &options, &unique)
    }
}

/// Std-blocking Maildir client: a [`MaildirStore`] and its options,
/// every request answered with pimalaya-stream's [`FsHost`].
///
/// [`FsHost`]: pimalaya_stream::fs::FsHost
#[cfg(feature = "std")]
#[cfg_attr(docsrs, doc(cfg(feature = "std")))]
#[derive(Debug)]
pub struct MaildirClientStd {
    /// Filesystem root, layout (fs / Maildir++) and info separator.
    pub store: MaildirStore,
    /// Where custom keywords live, and which headers a read strips.
    pub options: MaildirOptions,
    /// Acknowledge the sync requests without flushing anything.
    ///
    /// Off by default: a delivery reported done is on stable storage, at
    /// the cost of two flushes each. On, a bulk import runs at the speed
    /// of the page cache, and a power cut may lose or truncate the
    /// entries delivered shortly before it.
    pub skip_sync: bool,
    host: pimalaya_stream::fs::FsHost,
}

#[cfg(feature = "std")]
impl MaildirClientStd {
    /// Builds a client rooted at `root` in fs layout without filesystem
    /// checks. Flip `client.store.maildirpp = true` for Maildir++.
    ///
    /// The info separator of the store is the colon, and `;` on Windows,
    /// whose filesystems reserve the colon.
    pub fn new(root: impl Into<crate::path::MaildirFsPath>) -> Self {
        let separator = if cfg!(windows) {
            ';'
        } else {
            crate::maildir::SEPARATOR
        };

        Self {
            store: MaildirStore {
                root: root.into(),
                maildirpp: false,
                separator,
            },
            options: MaildirOptions::default(),
            skip_sync: false,
            host: Default::default(),
        }
    }

    /// Reads `entries`, listed from `maildir`, as
    /// [`MaildirClient::entry_read_many`] does, spread over
    /// [`std::thread::available_parallelism`] threads, each answering
    /// its reads with a host of its own.
    pub fn entry_read_many_par(
        &mut self,
        maildir: &Maildir,
        entries: &[MaildirEntry],
    ) -> Result<BTreeSet<MaildirFullEntry>, MaildirClientError> {
        use std::thread;

        if entries.len() <= 1 {
            return self.entry_read_many(maildir, entries);
        }

        let dovecot = self.options.dovecot_keywords;
        let table = self.run(crate::dovecot::dovecot_table(IO, maildir, dovecot))?;

        let threads = thread::available_parallelism().map_or(8, |n| n.get());
        let threads = threads.min(entries.len());
        let chunk_size = entries.len().div_ceil(threads);
        let (options, skip_sync) = (&self.options, self.skip_sync);
        let table = &table;

        thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);

            for chunk in entries.chunks(chunk_size) {
                handles.push(scope.spawn(move || {
                    let mut host = pimalaya_stream::fs::FsHost::new();
                    let mut read = Vec::with_capacity(chunk.len());

                    for entry in chunk {
                        let coroutine = crate::entry::read::entry_read(IO, entry, table, options);
                        let full = pump(&mut host, skip_sync, coroutine);
                        read.push(full.map_err(MaildirEntryReadError::from)?);
                    }

                    Ok::<_, MaildirEntryReadError>(read)
                }));
            }

            let mut out = BTreeSet::new();

            for handle in handles {
                out.extend(handle.join().expect("maildir worker thread panicked")?);
            }

            Ok(out)
        })
    }
}

#[cfg(feature = "std")]
impl MaildirClient for MaildirClientStd {
    fn run<F, T, E>(&mut self, coroutine: F) -> Result<T, MaildirClientError>
    where
        F: Future<Output = Result<T, E>>,
        MaildirClientError: From<E>,
    {
        Ok(pump(&mut self.host, self.skip_sync, coroutine)?)
    }

    fn store(&self) -> &MaildirStore {
        &self.store
    }

    fn options(&self) -> &MaildirOptions {
        &self.options
    }

    fn unique(&mut self) -> MaildirUnique {
        MaildirUnique::draw()
    }
}

/// Runs `coroutine` to completion over [`Fs`], answering its requests
/// with `host`, and its syncs done without flushing when `skip_sync`.
#[cfg(feature = "std")]
fn pump<F: Future>(
    host: &mut pimalaya_stream::fs::FsHost,
    skip_sync: bool,
    coroutine: F,
) -> F::Output {
    use core::pin::pin;

    use io_free::{
        buffer::ReadBufferNone,
        fs::{FsOutput, FsYield},
        pump::{Pump, PumpState},
    };

    let coroutine = pin!(coroutine);
    let mut buffer = ReadBufferNone::default();
    let mut pump = Pump::<Fs, _, _>::new(coroutine, &mut buffer);

    loop {
        match pump.resume() {
            PumpState::Complete(output) => break output,
            PumpState::Yielded {
                request: FsYield::FileSync(_),
                answer,
            } if skip_sync => answer.reply(FsOutput::FileSync(Ok(()))),
            PumpState::Yielded {
                request: FsYield::DirSync(_),
                answer,
            } if skip_sync => answer.reply(FsOutput::DirSync(Ok(()))),
            PumpState::Yielded { request, answer } => host.answer(request, answer),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use io_free::fs::FsError;

    use crate::{
        client::*,
        coroutine::script::{Ask, Reply, host, unique},
        path::MaildirFsPath,
    };

    /// A client of its own, answering every change done, every directory
    /// empty and every path missing, counting the unique names it drew.
    struct Own {
        store: MaildirStore,
        drawn: u32,
        asks: Vec<Ask>,
    }

    impl MaildirClient for Own {
        fn run<F, T, E>(&mut self, coroutine: F) -> Result<T, MaildirClientError>
        where
            F: Future<Output = Result<T, E>>,
            MaildirClientError: From<E>,
        {
            let run = host(coroutine, |ask| match ask {
                Ask::DirRead(_) => Reply::Entries(Vec::new()),
                Ask::Meta(_) => Reply::Fail(FsError::NotFound),
                _ => Reply::Done,
            });
            self.asks.extend(run.asks);
            Ok(run.output?)
        }

        fn store(&self) -> &MaildirStore {
            &self.store
        }

        fn unique(&mut self) -> MaildirUnique {
            self.drawn += 1;
            unique()
        }
    }

    #[test]
    fn only_an_operation_writing_a_file_of_its_own_draws_a_unique_name() {
        let store = MaildirStore {
            root: MaildirFsPath::from("root"),
            ..Default::default()
        };
        let mut client = Own {
            store,
            drawn: 0,
            asks: Vec::new(),
        };

        client.maildir_create("inbox").unwrap();
        assert_eq!(client.drawn, 0);
        assert_eq!(client.asks[0], Ask::dir_create("root/inbox"));

        let maildir = Maildir::from_path("root/inbox");
        let flags = MaildirFlags::default();
        let subdir = MaildirSubdir::New;
        let out = client.entry_store(&maildir, subdir, &flags, Vec::new());
        assert_eq!(out.unwrap().id, "1.#4M2P3.host");
        assert_eq!(client.drawn, 1);
    }
}
