---
cairn: log
change: two-level-tests
landed: 2026-12-14
---

# Two-level tests

io-maildir follows GUIDELINES tests-002 and io-free's family rulings of 2026-12-14 (change family-two-level-tests): unit tests in src/, hand-driven tests of the public coroutines in tests/ on one shared driver (ruling 10), integration tests on io-fs-std in a temporary directory, no module of the tests' own in a catalogue. The change stays active: questions 1, 4, 5 and 6 of its proposal wait on the owner.

- Testing capability: the three requirements rewritten (two levels, the hand driver, integration on a real store); client capability: the scenarios on a scripted catalogue and as futures replaced by "Commands on a real store".
- Moved to src/ as pure unit tests (60): tests/path.rs whole (src/path.rs 11, src/store.rs 10), tests/dovecot.rs `utils` and keyword_file.rs's stray-line test (src/dovecot/utils.rs 12), tests/entry.rs `headers` with keyword_fixes.rs's two header tests and name_guards.rs's line-break test rewritten on `inject_keywords` (src/entry/headers.rs 13), tests/entry.rs `unique` and three naming tests rewritten on `mint_id` (src/entry.rs 4, `the_name_takes_the_separator_of_its_maildir` renamed `the_name_escapes_the_separator_of_its_maildir`), tests/flag.rs `flags` and keyword_fixes.rs's two size-extension tests (src/flag.rs 10).
- Moved to the hand driver (1): name_guards.rs `loading_a_reserved_name_or_a_path_leaving_the_root_is_refused` to tests/maildir.rs `load`.
- Deleted, the fake (2 F): tests/client.rs and `ScriptedFs` (`pub mod fs`, 53 lines of tests/scripted/mod.rs); covered by tests/integration.rs `end_to_end`, src/entry.rs `the_name_is_made_of_the_answers_alone` and io-free tests/run_traits.rs `a_library_command_runs_on_an_async_catalogue`.
- Deleted, duplicates (21 D), each covering hand-driven or unit test named in the proposal: delivery_guards.rs 2, entry_kinds.rs 2, entry_lookup.rs 5, flag_fixes.rs 2, keyword_file.rs 2, list_sidecars.rs 1 (file gone), name_guards.rs 4 (file gone), separator.rs 1, store_guards.rs 2.
- Added, integration gaps on the OS (2): integration.rs `a_maildirpp_store_runs_every_command`, delivery_guards.rs `a_tmp_file_already_there_fails_the_delivery_naming_it`.
- store_guards.rs `loading_an_unsearchable_folder_names_the_permission_error` gated `#[cfg(unix)]`.
- Inline-qualified paths replaced by `use` (GUIDELINES crate-004): `io_free::app!` and `io_free::run_traits!` everywhere (src/client.rs, every doc example, tests, the example, README.md), `gethostname`, `mail_parser` and `std::path` in src/, `std::fs` and others in tests/. No behaviour change.
- Left: tests/skip_sync.rs and its `FsUnsynced` (question 4), the 18 unit twins of I tests (question 6), the Dovecot interop (question 5, a new container), the async commands on disk (io-fs-std serves no async catalogue).

Counts per binary, all features (default features alike), before then after: src/ unit 1 then 61; client.rs 2 then gone; delivery_guards.rs 5 then 4; dovecot.rs 22 then 11; entry.rs 65 then 51; entry_kinds.rs 3 then 1; entry_lookup.rs 8 then 3; flag.rs 28 then 20; flag_fixes.rs 3 then 1; integration.rs 1 then 2; keyword_file.rs 6 then 3; keyword_fixes.rs 8 then 4; keyword_reads.rs 7 then 7; list_sidecars.rs 1 then gone; maildir.rs 29 then 30; name_guards.rs 6 then gone; path.rs 21 then gone; separator.rs 3 then 2; skip_sync.rs 1 then 1; store_guards.rs 9 then 7; doc examples 19 run and 1 ignored, unchanged. Total 229 then 208: 23 deleted (21 D, 2 F), 2 added.
