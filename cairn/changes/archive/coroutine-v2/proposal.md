---
cairn: change
id: coroutine-v2
status: landed
created: 2026-12-06
---

# io-maildir onto io-free

## Why

Wave 3 of io-free's cairn/changes/family-migration (row io-maildir, P2, P3, owner rulings 2 and 3 of 2026-12-05): every io-* crate moves onto io-free, where a coroutine is a plain `async fn` and the host answers requests through a pump. Ruling 2 put the filesystem in a group of io-free shared by every filesystem crate, one request per path, answered by pimalaya-stream's `FsHost`; ruling 3 made the wall clock, randomness and identity parameters given before the call, never requests. The family alignment of 2026-12-06 (io-free cairn/changes/family-alignment, rulings 10, 11 and 13) fixes the shape the port is born in: the `MaildirClient`/`MaildirClientAsync` trait pair and its error under the `client` feature, buildable without `std`; the std client under `std`; Target_Verb trait methods; borrowed arguments; a scripted test host shaped like io-imap's.

## What

- The coroutines become `async fn(io, ..)` bounded by `coroutine::MaildirIo`, the requests of io-free's filesystem group they ask: one `FsPathMeta` per probe, one `FsDirRead` per directory, one `FsFileWrite`, `FsPathRename`, `FsFileSync`, `FsDirSync` and so on per path. The `MaildirCoroutine` trait, `MaildirYield`, `MaildirReply`, `MaildirCoroutineState`, `MaildirFileKind` and `maildir_try!` go, with every `UnexpectedArg` variant (a reply of the wrong kind now panics in io-free's driver). A failed request ends the coroutine with a `MaildirFsError` naming the path, but where the coroutine gives it a meaning (a missing subdirectory lists nothing, a missing keyword file names no keyword); an interruption always ends it.
- The inputs of a unique name (`WantsTime`, `WantsPid`, `WantsCounter`, `WantsHostname`) become one parameter, `entry::MaildirUnique`, given to the store, copy, move, keyword-file store and flag add and set coroutines; `MaildirUnique::draw` (`std`) reads them from the process, its counter process-wide as `WantsCounter`'s was.
- What 0.5.0's `MaildirClient` did with `std::fs` itself becomes coroutines: `maildir::load::maildir_load`, `entry::delete::maildir_entry_delete`, `entry::read::{maildir_entry_read, maildir_entry_read_many, maildir_entry_read_readable}`, and the walk of `list_maildirs` (unreadable folders, links back into the walk) moves into `maildir_list`. What it composed on top of the coroutines (keyword header injection, dovecot slot allocation and lookup, the keyword renaming of a copy or move, keyword resolution on read) moves into them, driven by `options::MaildirOptions`.
- `client::MaildirClient` and `client::MaildirClientAsync`: `run`, `store`, `unique` and `options` (none by default) to implement, every operation one coroutine over io-free's `Fs` vocabulary, generated twice from one list. `client::MaildirClientStd` (`std` feature) answers every request with pimalaya-stream's `FsHost`, acknowledges the syncs itself under `skip_sync`, and keeps the threaded batch read (`entry_read_many_par`), each thread with a host of its own.
- Features: `client` (the traits, `no_std`), `std` (the std client, `gethostname`, pimalaya-stream with `fs`), defaults `client`, `parser`, `serde`, `std`. io-free and pimalaya-stream come by git pins on their `coroutine-v2` branches; the MSRV rises to pimalaya-stream's 1.89.
- Tests: a scripted host (src/coroutine/script.rs: `script`, `run`, `Run`, plus `host` and an in-memory `tree`) in place of the hand-driven `resume` sequences; the integration tests run on `MaildirClientStd` over temporary directories.

## Behaviour kept and changed

Every requirement of cairn/spec keeps its meaning; the delta rewrites the ones naming the old requests, types and methods, and the counts of requests, which per-path requests change. Deliberate changes, each in delta.md: the inputs of a unique name are given, not asked; a delivery into a Maildir without `tmp/` creates it only after the creation of its empty file there failed, then creates that file again, and every delivery creates its file under `tmp/` empty and new before filling it and probes the final name before the rename, so it never replaces an entry; a copy or a move renaming keyword letters delivers the entry under its new letters at once; a symbolic link to nothing is no entry gone (io-free reports it `Missing` with `link` set, where 0.5.0's client said `Other`), so a listing does not read again for it, and a link removed while read is skipped rather than read again; a directory read on a path whose parent is a file answers nothing (pimalaya-stream maps `ENOTDIR` to `NotFound`) where 0.5.0's client failed.

## Consumers

Himalaya src/maildir and carillon are not changed here; the report of this change lists what they move to (trait methods, `MaildirClientStd`, `MaildirOptions`, outputs instead of tuples).
