---
cairn: tasks
change: pre-merge-review
---

# Tasks

- [x] Regression test `a_flag_write_replaces_no_other_entry` (tests/flag_fixes.rs): `new/abc` holds A, `cur/abc:2,S` holds B, `flags_add(Seen, "abc")` must fail and leave both. Seen failing on the code before: `panicked at tests/flag_fixes.rs:126:5`, the `added.is_err()` assertion, the write having returned `Ok` with B lost.
- [x] src/flag/add.rs `flags_rename`: `path_free` before a rename changing the path; docs of the three public flag coroutines say so.
- [x] Errors by hand in every module, thiserror dropped from Cargo.toml; each `From` checked needed by removing it and building (all 55 are needed: `?` in the coroutines, `MaildirClientError: From<E>` in `run`).
- [x] `MaildirFsError` message without its cause; tests/store_guards.rs asserting a cause (`ermission denied`) now read the whole chain through a `chain` helper walking `source()`, asserting the same path and cause.
- [x] `MaildirClientError::{MaildirDovecotLoad, MaildirDovecotStore}` renamed `DovecotLoad`, `DovecotStore`.
- [x] `rust-version = "1.92"` (owner ruling, 2026-12-06).
- [x] CHANGELOG: Fixed entry for the flag write, Changed entries for the errors, the renames and the MSRV; the `[Unreleased]` openings put in the past tense (changelog-001).
- [x] Fold into cairn/spec/flags.md and cairn/spec/client.md, log, archive.
