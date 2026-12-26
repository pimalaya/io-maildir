---
cairn: log
change: pre-merge-review
landed: 2026-12-06
---

# Pre-merge review fixes

The coherence review of 2026-12-06, before `coroutine-v2` is merged and released as v1.0.0, found a flag write replacing another entry, errors still derived and printing their cause twice, and two client error variants repeating the crate prefix.

A flag write (`maildir_flags_add`, `maildir_flags_remove`, `maildir_flags_set`, through `flags_rename`) now probes its new name with `path_free` before a rename changing the path, failing with `AlreadyExists` naming it, so two files under one unique name never cost one of them. Test `a_flag_write_replaces_no_other_entry` (tests/flag_fixes.rs), seen failing on the code before at its `added.is_err()` assertion: the write returned `Ok` and `cur/abc:2,S` was replaced.

Every error is written by hand and thiserror left Cargo.toml (GUIDELINES crate-008). `MaildirFsError` reads `Maildir filesystem request on <path> failed` and returns its `FsError` as source, where it printed `<path>: <cause>` and returned the same cause (crate-009); the wrappers forward their inner error's message and source. Every former `#[from]` stays a `From`, each checked needed by removing it and building. The tests of tests/store_guards.rs asserting a permission cause read the whole chain through a `chain` helper. `MaildirClientError::MaildirDovecotLoad` and `MaildirDovecotStore` are `DovecotLoad` and `DovecotStore`. The MSRV is 1.92, the family's single one (owner ruling, 2026-12-06).

Capabilities moved: flags ("A flag write replaces no other entry" added), client ("An error says its own level" added).
