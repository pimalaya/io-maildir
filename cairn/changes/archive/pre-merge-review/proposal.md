---
cairn: change
id: pre-merge-review
status: landed
created: 2026-12-06
---

# Pre-merge review fixes

## Why

The coherence review of 2026-12-06, run before `coroutine-v2` is squash-merged and released as v1.0.0, found three things in io-maildir. A flag write renamed an entry onto its new name without checking it, so with two files under one unique name (`new/abc` and `cur/abc:2,S`) adding `S` to the first destroyed the second, where every other write probes its target first (delivery.md, "replace no entry"). The errors still derived with thiserror, against GUIDELINES crate-008, and `MaildirFsError` printed the `FsError` it also returned as its source (`{path}: {err}`), against crate-009, so a chain printed its cause twice. And two variants of `MaildirClientError`, `MaildirDovecotLoad` and `MaildirDovecotStore`, repeated the crate prefix the others drop.

The owner also ruled one MSRV for the whole family, 1.92.

## What

- `flags_rename`, shared by `maildir_flags_add`, `maildir_flags_remove` and `maildir_flags_set`, probes the new name with `path_free` before a rename that changes the path; a name taken fails the write with `AlreadyExists` naming it, both files untouched.
- Every error is written by hand (`core::fmt::Display`, `core::error::Error`, `From` only where `?` or the client's `run` bound needs it, which turned out to be every former `#[from]`), thiserror leaves Cargo.toml. A message says its own level only: `MaildirFsError` reads `Maildir filesystem request on <path> failed`, its `FsError` returned by `source()`; the wrappers stay transparent, forwarding the message and the source of the error they hold.
- `MaildirClientError::MaildirDovecotLoad` and `MaildirDovecotStore` become `DovecotLoad` and `DovecotStore` (Target_Verb without the crate prefix, as the family's ruling 12 did for io-smtp's `Greeting`).
- `rust-version` is 1.92.

Consumers: Himalaya matches `MaildirClientError::MaildirLoad` and `EntryGet` only and needs `MaildirClientError: From<E>` for every coroutine error, all kept, so it builds unchanged; a log or a test of its own printing a maildir error with `to_string()` now reads one level, and walks `source()` for the cause.
