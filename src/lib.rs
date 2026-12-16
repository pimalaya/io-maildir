#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]

//! # io-maildir
//!
//! I/O-free Maildir coroutines: every Maildir operation is a plain
//! `async fn` over [io-free](io_free) that asks the filesystem requests
//! it needs (read this directory, write that file, rename it), one path
//! per request, instead of performing them itself. The application owns
//! the syscalls: its catalogue (`app!`) answers the requests, whatever
//! the runtime (blocking, async, in-memory tests). The crate ships no
//! client building its own host.
//!
//! ## Layout: one module per Maildir concept
//!
//! Maildir is a de-facto format rather than an RFC, so the source tree
//! is organised by concept instead of by specification number. Each
//! concept folder holds its coroutines next to the sibling file
//! carrying the shared types they operate on:
//!
//! [`maildir`] manages the cur/new/tmp directory tree (create, delete,
//! list, load, rename) and owns the [`maildir::Maildir`] handle and the
//! [`maildir::MaildirSubdir`] enum. [`entry`] implements the delivery
//! protocol and the entry lifecycle (store, get, read, list, locate,
//! copy, move, delete) and owns the [`entry::MaildirEntry`] handle, the
//! [`entry::MaildirFullEntry`] body and the [`entry::MaildirUnique`]
//! inputs a delivery names its entry after. [`flag`] rewrites the
//! `:2,<flags>` info suffix on entry filenames (add, remove, set) and
//! owns the [`flag::MaildirFlags`] set. [`dovecot`] reads and writes the
//! `dovecot-keywords` sidecar mapping slot letters to custom keywords.
//!
//! Code shared across those concepts lives at the crate root:
//! [`coroutine`] holds the [`coroutine::MaildirIo`] bound every
//! coroutine runs over and the [`coroutine::MaildirFsError`] naming a
//! failed path; [`options`] holds the [`options::MaildirOptions`] saying
//! where custom keywords live; [`path`] holds the literal
//! [`path::MaildirFsPath`] and the logical [`path::MaildirPath`];
//! [`store`] holds the [`store::MaildirStore`] that resolves a logical
//! mailbox name to an on-disk path under the fs or Maildir++ layout. The
//! [`client`] module (`client` feature) carries the
//! [`client::MaildirRun`] and [`client::MaildirRunAsync`] commands,
//! io-free's runners extended with every operation, the
//! [`client::MaildirSession`] they are lent and their error in
//! [`client::error`].
//!
//! ## The coroutine contract
//!
//! Every coroutine is an `async fn` taking an [`Io`](io_free::io::Io)
//! token over any vocabulary holding the requests of
//! [`coroutine::MaildirIo`]: an application's catalogue holding a
//! filesystem module, or io-fs's own [`Fs`](io_fs::Fs) group in
//! tests. The wall clock, the process id, a counter and the host name a
//! delivery mints a unique name from are given to the coroutine before
//! it runs, as a [`entry::MaildirUnique`]: the core keeps no state, asks
//! no clock and carries no target-specific code.
//!
//! ## Naming
//!
//! Coroutines follow the Maildir-Target-Verb scheme
//! ([`entry::store::maildir_entry_store`],
//! [`flag::add::maildir_flags_add`]) with Error and Output companions;
//! each command of the runners bears the name of the coroutine it runs
//! ([`client::MaildirRun::maildir_entry_store`]).
//!
//! ## Features
//!
//! The I/O-free coroutines are always present and need no feature. The
//! `client` feature adds the commands, `no_std` still; the `std` feature
//! adds [`entry::MaildirUnique::draw`], reading the unique-name inputs
//! from the process.
//! The `parser` feature pulls mail-parser in to expose
//! [`entry::MaildirFullEntry::parsed`], and the `serde` feature
//! forwards serde support to mail-parser so parsed entries serialise.
//! The `pim` feature adds the [`pim`] module: a store as a backend of
//! io-pim's contract, [`pim::MaildirPimBackend`].
//!
//! Runnable programs live in the [examples] folder, and the tests
//! demonstrate real usage.
//!
//! [examples]: https://github.com/pimalaya/io-maildir/tree/master/examples

#[macro_use]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

#[cfg(feature = "client")]
#[cfg_attr(docsrs, doc(cfg(feature = "client")))]
pub mod client;
pub mod coroutine;
pub mod dovecot;
pub mod entry;
pub mod flag;
pub mod maildir;
pub mod options;
pub mod path;
#[cfg(feature = "pim")]
#[cfg_attr(docsrs, doc(cfg(feature = "pim")))]
pub mod pim;
pub mod store;
