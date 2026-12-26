---
cairn: delta
change: the-app-catalogue
---

The full text of each requirement is in the folded spec; this delta names what moved.

## ADDED Requirements

In client:

- "Commands extend the runners": `MaildirRun` and `MaildirRunAsync` from `run_traits!`, bound by `MaildirIo`, one command per operation named after its coroutine, returning `MaildirClientError`, the async twin `Send`; `MaildirSession` lent to the commands resolving a name or reading options; a `MaildirUnique` argument for the commands that may write a file of their own; no client building its own host.

In testing:

- "Commands run on test catalogues": the scripted `fs` module, io-free-hosts' `fs::std` through tests/on_disk/mod.rs in temporary directories, io-free-hosts a dev-dependency only.

## MODIFIED Requirements

In delivery:

- "A unique name minted per delivery": fresh inputs per command writing a file, which `MaildirUnique::draw` (`std`) gives, instead of `MaildirClient::unique`.
- "A delivery reported done is flushed to stable storage": the application's filesystem module answers the flushes; skipping them is a module of its own, no longer `MaildirClientStd::skip_sync`. Scenario "A bulk import with skip_sync" becomes "A bulk import on a module skipping the flushes".
- "A copy and a move return the id they minted": names the coroutines and commands.

In flags: the Windows separator is set by `MaildirSession::new` instead of `MaildirClientStd::new`.

In listing: `ENOTDIR` read as `NotFound` by io-free-hosts' `FsHostStd` instead of pimalaya-stream.

In entry-lookup: "Many identifiers resolve from one read" names the coroutine and the command.

## REMOVED Requirements

In client:

- "The client traits carry every operation": `MaildirClient`, `MaildirClientAsync` and `MaildirClientStd` are gone, with `skip_sync` and `entry_read_many_par`.
