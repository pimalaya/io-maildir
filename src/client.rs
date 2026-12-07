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

pub mod error;
#[cfg(feature = "std")]
#[cfg_attr(docsrs, doc(cfg(feature = "std")))]
pub mod std;

use core::future::Future;

use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec::Vec,
};

use io_free::{fs::Fs, io::Io};

use crate::{
    client::error::MaildirClientError,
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

/// The vocabulary token every client operation runs with.
pub const IO: Io<Fs> = Io::new();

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
