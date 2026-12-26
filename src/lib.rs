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
//! copy, move, delete) and owns the [`entry::MaildirEntry`] handle and
//! the [`entry::MaildirFullEntry`] body. [`flag`] rewrites the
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
//! filesystem, a time and an env module. A delivery mints a unique name
//! from the host's wall clock, process id and name, asked with io-time's
//! [`TimeWall`](io_time::TimeWall) and io-env's
//! [`EnvPidGet`](io_env::EnvPidGet) and
//! [`EnvHostnameGet`](io_env::EnvHostnameGet) when it names the file,
//! and a process-wide counter: the core asks no clock of its own and
//! carries no target-specific code.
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
//! adds the conversions between [`path::MaildirFsPath`] and std's paths.
//! The `pim` feature adds the [`pim`] module: a store as a backend of
//! io-pim's contract, [`pim::MaildirPimConfig`].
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
