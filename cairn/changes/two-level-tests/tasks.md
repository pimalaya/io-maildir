---
cairn: tasks
change: two-level-tests
---

# Tasks

- [ ] Owner rulings: Q6 answered by io-free's family ruling 10 (the 111 H tests stay in tests/ on the one shared hand driver, tests/scripted/mod.rs; `tree` stays as it is, which makes question 2 moot). Open: question 1 (confirm the I/D sorting rule, applied as written), question 4 (tests/skip_sync.rs deleted or moved to examples/), question 5 (a Dovecot container), question 6 (unit twins beside the I tests).
- [x] Write delta.md: the three requirements of cairn/spec/testing.md rewritten (unit tests in src/, hand-driven tests in tests/ on one driver, integration on io-fs-std in a temporary directory, no host module of the tests' own in a catalogue), the client spec's scenarios "Commands on a catalogue" and "Commands as futures" replaced by "Commands on a real store".
- [x] Delete the fakes and their F tests: tests/client.rs (2 tests, catalogues on `ScriptedFs`) and `pub mod fs` of tests/scripted/mod.rs (53 lines).
- [ ] tests/skip_sync.rs (F, `FsUnsynced`, 44 lines): left as it is, bound to question 4.
- [x] Move the 60 U tests into the test module of their file as pure unit tests: src/path.rs (11), src/store.rs (10), src/dovecot/utils.rs (12), src/entry/headers.rs (13, three of them rewritten on `inject_keywords`), src/entry.rs (4: `two_draws_never_share_a_counter` and three on `mint_id`; `the_name_takes_the_separator_of_its_maildir` became `the_name_escapes_the_separator_of_its_maildir`, the separator a stored name carries being pinned on disk by separator.rs `a_store_writes_and_reads_its_own_separator`), src/flag.rs (10).
- [x] Write the C test: `loading_a_reserved_name_or_a_path_leaving_the_root_is_refused` in tests/maildir.rs `load`, `maildir_load` driven by hand with an empty script (no request asked, `NotAFolder`); the on-disk one deleted.
- [ ] Add the 18 hand-driven unit twins of the I tests marked "twin missing": bound to question 6, not done.
- [x] Delete the 21 D tests, then the on-disk binaries left empty (tests/list_sidecars.rs, tests/name_guards.rs).
- [x] Gate `loading_an_unsearchable_folder_names_the_permission_error` (tests/store_guards.rs) with `#[cfg(unix)]`.
- [x] Fill the integration gaps on the OS: gap 2, tests/integration.rs `a_maildirpp_store_runs_every_command`; gap 3, tests/delivery_guards.rs `a_tmp_file_already_there_fails_the_delivery_naming_it`.
- [ ] Gap 1 (async commands on a temporary store): waits on io-fs-std serving async catalogues (family open question). Gap 4 (Dovecot interop): waits on question 5, a new container.
- [x] Hand-driven tests: stay in tests/ (ruling 10); nothing moves.
- [x] Update CONTRIBUTING.md line 19, and the headers of tests/scripted/mod.rs, tests/dovecot.rs, tests/entry.rs, tests/flag.rs, tests/maildir.rs.
- [x] Replace the inline-qualified paths (GUIDELINES crate-004): `io_free::app!` and `io_free::run_traits!` in src/client.rs, the 21 doc examples, tests/on_disk/mod.rs, tests/skip_sync.rs, examples/std_store_entry.rs and README.md; `gethostname::gethostname`, `mail_parser::*` (src/entry.rs) and `std::path::*` (src/path.rs) imported; `std::fs`, `io_fs`, `tempfile`, `std::os::unix::fs::symlink` and `alloc::vec!` paths in tests/.
- [x] Gate: `cargo fmt --check`, clippy `-D warnings` with all, default and no default features, `cargo test` with all, default and no default features, `cargo deny check`, cairn/verify.sh; counts per binary before (228 in tests/, 1 in src/, 19 doc examples run and 1 ignored) and after (147 in tests/, 61 in src/, doc examples unchanged) in the log entry.
- [x] Fold the delta into cairn/spec/testing.md and cairn/spec/client.md, write cairn/log/2026-12-14-two-level-tests.md.
- [ ] Archive as landed once questions 1, 4, 5 and 6 are ruled and done.

## D covers

| Row | Covering repository and test |
|---|---|
| tests/client.rs `the_commands_run_as_futures` (F, deleted) | io-free tests/run_traits.rs `a_library_command_runs_on_an_async_catalogue` (itself an F row of io-free's inventory, moving to a host crate under ruling 11) |
