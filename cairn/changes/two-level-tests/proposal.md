---
cairn: change
id: two-level-tests
status: active
created: 2026-12-14
---

# Two-level tests

## Why

GUIDELINES tests-002, ruled 2026-12-14 (io-free cairn/changes/family-two-level-tests, rulings 1 to 9 and its correction): a crate tests on two levels. Unit tests live in src/ and drive a coroutine by hand, touching no network. Integration tests live in tests/ and run production code through the public interface against real implementations, the operating system included: a temporary directory over io-fs-std is a real implementation, so the question 1 of the first inventory is answered. A hand-written module standing in for a host inside an `app!` catalogue is a fake and goes. Production code holds no test code.

io-maildir's layout, ruled 2026-12-07 and written in cairn/spec/testing.md, puts every test through the public API in tests/: nineteen binaries, five running the coroutines by hand through tests/scripted/mod.rs, thirteen running the commands on io-fs-std in a temporary directory (tests/on_disk/mod.rs), one (tests/path.rs) pure. src/ holds one unit test.

This revision replaces the inventory written earlier on 2026-12-14, before rulings 2, 5, 6, 8 and 9 and the correction. It is the inventory only: no code changes with it.

## What the helpers are

Read on 2026-12-14, not trusted by name:

- tests/scripted/mod.rs `host` (lines 296-318) resumes a `Pump` over the coroutine in the test's own thread and answers each `FsYield` with the reply a closure gives. `script` and `run` (194-213) give the replies of a list of steps, each request compared whole; `tree` (214-295) computes them from an in-memory listing of paths, acknowledging every change. No catalogue, no socket, no peer: these are HAND DRIVERS, and every test using them is H (Q6 decides their place). `tree` is an answering function of 82 lines that models directory reads, which the first inventory asked about (its question 2); it stays a hand driver under the correction, and question 2 below keeps only the readability point.
- tests/scripted/mod.rs `pub mod fs` (lines 412-464, 53 lines): `ScriptedFs`, an `app::Module` implementing `Serve` and `ServeAsync`, standing in for the filesystem host inside the `app!` and `app_async!` catalogues of tests/client.rs. A FAKE.
- tests/skip_sync.rs `mod unsynced` (lines 22-58, 37 lines) and `mod skipping` (59-65): `FsUnsynced`, io-fs-std's host wrapped to acknowledge `FileSync` and `DirSync` without flushing, inside an `app!` catalogue. A hand-written host module: a FAKE, even though every other request reaches the real filesystem.
- tests/on_disk/mod.rs (31 lines): `OnDisk`, an `app!` catalogue over io-fs-std's own module and the `MaildirSession` of a store in a temporary directory. The real implementation: tests on it are integration (I) unless they duplicate a hand-driven test while the filesystem plays no part (D).

## Inventory

228 tests in tests/ (counted by test attribute), 1 unit test in src/ (src/flag.rs `an_experimental_info_section_is_foreign`, pure, already compliant), 20 doc examples (`no_run` or `ignore`, compiled only, out of scope).

| Category | Count | From hand-driver binaries | From tests/path.rs | From fake catalogues | From on-disk binaries |
|---|---|---|---|---|---|
| U, pure function, rewrite as a unit test in src/ | 60 | 33 | 21 | 0 | 6 |
| H, hand-driver test already in tests/ (place: Q6) | 111 | 111 | 0 | 0 | 0 |
| I, integration on the OS (temporary directory over io-fs-std) | 32 | 0 | 0 | 0 | 32 |
| D, duplicate, delete | 21 | 0 | 0 | 0 | 21 |
| F, through a fake module | 3 | 0 | 0 | 3 | 0 |
| C, becomes a hand-driven test of a named coroutine | 1 | 0 | 0 | 0 | 1 |
| O, P, G, K | 0 | 0 | 0 | 0 | 0 |

No test is O (a library, no application orchestration), P (no host or session failure policy: `MaildirSession` holds a store and options only), G (no counting allocator or capturing logger in any binary) or K.

Per binary (tests, then categories):

| Binary | Runs on | Tests | U | H | I | D | F | C |
|---|---|---|---|---|---|---|---|---|
| tests/client.rs | fake `ScriptedFs` in `app!` and `app_async!` | 2 | 0 | 0 | 0 | 0 | 2 | 0 |
| tests/dovecot.rs | hand driver (`script`, `host`) | 22 | 11 | 11 | 0 | 0 | 0 | 0 |
| tests/entry.rs | hand driver (`script`, `run`, `tree`) | 65 | 14 | 51 | 0 | 0 | 0 | 0 |
| tests/flag.rs | hand driver (`tree`) | 28 | 8 | 20 | 0 | 0 | 0 | 0 |
| tests/maildir.rs | hand driver (`script`, `tree`) | 29 | 0 | 29 | 0 | 0 | 0 | 0 |
| tests/path.rs | nothing | 21 | 21 | 0 | 0 | 0 | 0 | 0 |
| tests/delivery_guards.rs | on disk | 5 | 0 | 0 | 3 | 2 | 0 | 0 |
| tests/entry_kinds.rs | on disk | 3 | 0 | 0 | 1 | 2 | 0 | 0 |
| tests/entry_lookup.rs | on disk | 8 | 0 | 0 | 3 | 5 | 0 | 0 |
| tests/flag_fixes.rs | on disk | 3 | 0 | 0 | 1 | 2 | 0 | 0 |
| tests/integration.rs | on disk | 1 | 0 | 0 | 1 | 0 | 0 | 0 |
| tests/keyword_file.rs | on disk | 6 | 1 | 0 | 3 | 2 | 0 | 0 |
| tests/keyword_fixes.rs | on disk | 8 | 4 | 0 | 4 | 0 | 0 | 0 |
| tests/keyword_reads.rs | on disk | 7 | 0 | 0 | 7 | 0 | 0 | 0 |
| tests/list_sidecars.rs | on disk | 1 | 0 | 0 | 0 | 1 | 0 | 0 |
| tests/name_guards.rs | on disk | 6 | 1 | 0 | 0 | 4 | 0 | 1 |
| tests/separator.rs | on disk | 3 | 0 | 0 | 2 | 1 | 0 | 0 |
| tests/skip_sync.rs | fake `FsUnsynced` over io-fs-std | 1 | 0 | 0 | 0 | 0 | 1 | 0 |
| tests/store_guards.rs | on disk | 9 | 0 | 0 | 7 | 2 | 0 | 0 |

How the on-disk binaries were sorted: a test is I when its outcome depends on what the real filesystem does (an error kind the OS produces, a symlink, a mode bit, a round trip through several commands, a Maildir++ tree renamed for real); it is D when the coroutine decides alone on ordinary answers and a hand-driven test pins the same decision; it is C when the coroutine refuses before any request, so the disk plays no part and no hand-driven test exists yet. 18 I tests pin a decision that no hand-driven test covers yet: they stay, and the unit twin is added (tasks), so the failure path is covered at both levels.

After the change: src/ holds 1 + 60 U + 1 C + 18 new unit twins, plus the 111 H tests if Q6 moves them down; tests/ holds the 32 I tests (and the 111 H if Q6 keeps them there); 24 tests are deleted (21 D, 3 F), each with its covering test named.

## Tables

Targets: a coroutine is named by its function and file; "by hand" means the test resumes the coroutine, checks each request it yields and answers it. An H row runs on the hand driver of tests/scripted/mod.rs lines 1-213 and 296-410 (`Ask`, `Reply`, `Step`, `Run`, `entries`, `script`, `run`, `host`, the request and answer mapping, `unique`: 328 lines); a row whose reason says "(tree)" also uses `tree` (lines 214-295, 82 lines).

### tests/client.rs

| Test | Cat | Reason | Target |
|---|---|---|---|
| the_commands_take_the_store_of_the_session_and_the_unique_given | F | Runs on the fake `ScriptedFs` in an `app!` catalogue. That the commands resolve under the session's store and mint from the unique given is shown on the real filesystem by every on-disk test. | delete; covered by tests/integration.rs `end_to_end` (the store) and entry.rs store::the_name_is_made_of_the_answers_alone (the unique) |
| the_commands_run_as_futures | F | Runs on the fake `ScriptedFs` in an `app_async!` catalogue. `run_traits!` generates the async twin; io-free tests that path. | delete; covered by io-free tests/run_traits.rs `a_library_command_runs_on_an_async_catalogue`; the integration twin waits on io-fs-std serving an async catalogue (gap 1) |

### tests/dovecot.rs

| Test | Cat | Reason | Target |
|---|---|---|---|
| load::missing_file_returns_empty_table | H | Load answers an empty table to a missing file. | `maildir_dovecot_load` (src/dovecot/load.rs): meta answered `NotFound` |
| load::present_file_returns_parsed_table | H | Load reads and parses a present file. | `maildir_dovecot_load`: meta `File`, read answered two lines |
| store::the_file_is_replaced_through_tmp_and_synced | H | The request order of a table write. | `maildir_dovecot_store` (src/dovecot/store.rs): exists, read, create, write, sync, rename, sync dir |
| store::a_missing_file_is_written_from_the_table | H | A missing file is written without a read. | `maildir_dovecot_store`: meta `NotFound` |
| store::the_lines_beyond_the_letters_are_kept_in_place | H | Lines past slot 25 survive a rewrite. | `maildir_dovecot_store`: bytes written |
| store::a_file_that_does_not_parse_is_left_alone | H | A malformed file refuses the write. | `maildir_dovecot_store`: read answered four malformed files, `Malformed` |
| store::a_tmp_gone_is_created_before_the_file_is_written | H | A missing tmp/ is made and the create asked again. | `maildir_dovecot_store`: create answered `NotFound` |
| store::a_sync_failing_removes_the_tmp_file | H | Failure path: sync fails, tmp file removed. | `maildir_dovecot_store`: file sync answered `PermissionDenied` |
| store::a_rename_failing_removes_the_tmp_file | H | Failure path: rename fails, tmp file removed. | `maildir_dovecot_store`: rename answered `PermissionDenied` |
| store::a_tmp_file_that_cannot_be_removed_keeps_the_error_of_the_store | H | The first error wins over the cleanup's. | `maildir_dovecot_store`: removal answered a failure |
| store::an_interrupted_read_writes_nothing | H | An interruption ends the store before any write. | `maildir_dovecot_store`: meta answered `Interrupted` |
| utils::parse_dovecot_table_basic | U | Pure parser. | `parse_dovecot_keywords` (src/dovecot/utils.rs) |
| utils::parse_dovecot_table_with_gaps | U | Pure parser. | `parse_dovecot_keywords` |
| utils::parse_dovecot_table_drops_overflow | U | Pure parser. | `parse_dovecot_keywords` |
| utils::serialize_dovecot_table_deterministic | U | Pure renderer. | `serialize_dovecot_keywords` |
| utils::allocate_returns_existing_slot | U | Pure slot decision. | `allocate_keyword_slot` |
| utils::a_name_is_found_whatever_its_case | U | Pure lookup. | `keyword_slot`, `allocate_keyword_slot` |
| utils::allocate_picks_lowest_free_slot | U | Pure slot decision. | `allocate_keyword_slot` |
| utils::allocate_refuses_a_keyword_that_would_not_read_back | U | Pure keyword check. | `allocate_keyword_slot` |
| utils::allocate_returns_the_slot_of_a_name_the_file_already_holds | U | Pure slot decision. | `allocate_keyword_slot` |
| utils::serialize_skips_a_name_holding_a_line_break | U | Pure renderer. | `serialize_dovecot_keywords` |
| utils::allocate_returns_none_when_full | U | Pure slot decision. | `allocate_keyword_slot` |

### tests/entry.rs

| Test | Cat | Reason | Target |
|---|---|---|---|
| unique::two_draws_never_share_a_counter | U | Reads the process, no filesystem. | `MaildirUnique::draw` (src/entry.rs, `std`) |
| copy::cur_copy_stages_in_tmp_mints_fresh_id_and_preserves_flags | H | The request order of a copy. | `maildir_entry_copy` (src/entry/copy.rs) |
| copy::a_name_taken_in_the_target_fails_the_copy_and_removes_the_tmp_file | H | Failure path: target name taken. | `maildir_entry_copy`: meta of the target answered `File` |
| copy::a_failed_copy_removes_its_tmp_file_and_names_the_source | H | Failure path: copy fails. | `maildir_entry_copy`: file copy answered a failure |
| copy::a_sync_failing_removes_the_tmp_file | H | Failure path: sync fails. | `maildir_entry_copy`: file sync answered a failure |
| copy::a_rename_failing_removes_the_tmp_file | H | Failure path: rename fails. | `maildir_entry_copy`: rename answered a failure |
| copy::a_tmp_file_that_cannot_be_removed_keeps_the_error_of_the_copy | H | The first error wins over the cleanup's. | `maildir_entry_copy`: removal answered a failure |
| copy::a_target_tmp_gone_is_created_before_the_copy | H | A missing target tmp/ is made. | `maildir_entry_copy`: copy answered `NotFound` |
| copy::a_copy_of_a_missing_entry_fails_before_any_change | H | Not found before any write (tree). | `maildir_entry_copy`: empty directory reads |
| delete::the_located_file_is_removed | H | Delete removes the located file (tree). | `maildir_entry_delete` (src/entry/delete.rs) |
| headers::extract_x_keywords_comma_separated | U | Pure header parser. | `extract_keywords_header` (src/entry/headers.rs) |
| headers::extract_x_label_space_separated | U | Pure header parser. | `extract_keywords_header` |
| headers::extract_handles_line_folding | U | Pure header parser. | `extract_keywords_header` |
| headers::extract_missing_header | U | Pure header parser. | `extract_keywords_header` |
| headers::strip_removes_named_headers | U | Pure header edit. | `strip_headers` |
| headers::strip_removes_folded_continuations | U | Pure header edit. | `strip_headers` |
| headers::strip_case_insensitive | U | Pure header edit. | `strip_headers` |
| headers::inject_after_date_header | U | Pure header edit. | `inject_header` |
| headers::inject_without_date_prepends | U | Pure header edit. | `inject_header` |
| headers::inject_lf_message_keeps_lf | U | Pure header edit. | `inject_header` |
| list::empty_maildir_returns_empty | H | Two reads, nothing listed (tree). | `maildir_entry_list` (src/entry/list.rs) |
| list::a_listing_keeps_the_files_and_costs_one_read_of_each_subdirectory | H | Kinds filtered, one read per subdirectory (tree). | `maildir_entry_list` |
| list::an_entry_gone_while_read_is_listed_under_the_name_it_took | H | A rename race reads again (tree, two trees). | `maildir_entry_list`: second reads answer the new name |
| list::a_maildir_that_keeps_changing_is_an_error_not_a_short_listing | H | Failure path: three unstable passes (tree). | `maildir_entry_list` |
| list::a_dangling_link_is_skipped_without_reading_again | H | A dangling link is no race. | `maildir_entry_list`: cur read answered a link of kind `Missing` |
| locate::found_in_new_returns_ok | H | Probe order finds new/ (tree). | `maildir_entry_locate` (src/entry/locate.rs) |
| locate::not_found_returns_error | H | Not found after the probes and scans (tree). | `maildir_entry_locate` |
| locate::suffixed_new_is_found_by_logical_id_with_flags | H | Scan matches the id before the separator (tree). | `maildir_entry_locate` |
| locate::prefix_cur_candidate_is_not_a_match | H | A prefix is no match (tree). | `maildir_entry_locate` |
| locate::exact_complete_basename_and_stale_suffix_are_handled_exactly | H | Exact basename vs stale suffix (tree). | `maildir_entry_locate` |
| locate::scan_priority_is_new_then_cur_then_lexicographic | H | Scan order (tree). | `maildir_entry_locate` |
| locate::exact_tmp_flags_are_parsed_and_suffixed_tmp_is_not_scanned | H | tmp/ probed, never scanned (tree). | `maildir_entry_locate` |
| locate::invalid_inputs_fail_before_yielding | H | Refusal before any request. | `maildir_entry_locate`: first resume completes with an error |
| locate::a_backslash_is_a_valid_basename_on_the_colon | H | Separator-dependent name check (tree). | `maildir_entry_locate` |
| locate::candidates_that_are_no_files_are_skipped | H | Directories and others skipped (tree). | `maildir_entry_locate` |
| locate::a_candidate_gone_while_read_is_located_under_the_name_it_took | H | Rename race (tree, two trees). | `maildir_entry_locate` |
| locate::a_candidate_that_stays_gone_is_not_found | H | Bounded retry then not found (tree). | `maildir_entry_locate` |
| locate::a_complete_basename_costs_no_directory_read | H | Probe only, no scan (tree). | `maildir_entry_locate` |
| locate::an_exact_name_wins_over_a_scanned_one | H | Probe beats scan (tree). | `maildir_entry_locate` |
| locate::a_dangling_link_is_no_entry_gone | H | A dangling link is not retried. | `maildir_entry_locate`: read answered a link of kind `Missing` |
| locate_many::any_number_of_ids_costs_one_read_of_each_subdirectory | H | Request count of a batch (tree). | `maildir_entry_locate_many` (src/entry/locate_many.rs) |
| locate_many::each_id_resolves_as_it_does_alone | H | Batch agrees with single locate (tree). | `maildir_entry_locate_many` against `maildir_entry_locate` |
| locate_many::a_match_gone_while_read_is_looked_for_again | H | Rename race in a batch (tree, two trees). | `maildir_entry_locate_many` |
| move::cur_move_mints_fresh_id_and_preserves_flags | H | The request order of a move. | `maildir_entry_move` (src/entry/move.rs) |
| move::a_name_taken_in_the_target_fails_the_move_before_the_rename | H | Failure path: target name taken. | `maildir_entry_move`: meta of the target answered `File` |
| read::an_unreadable_entry_is_returned_and_the_rest_read | H | Failure path: one read fails, the rest read. | `maildir_entry_read_readable` (src/entry/read.rs): second read answered `PermissionDenied` |
| read::an_interruption_ends_the_reads | H | Failure path: an interruption ends the batch. | `maildir_entry_read_readable`: first read answered `Interrupted` |
| store::full_flow_returns_ok | H | The request order of a delivery. | `maildir_entry_store` (src/entry/store.rs) |
| store::a_name_taken_fails_the_delivery_and_removes_the_tmp_file | H | Failure path: final name taken. | `maildir_entry_store`: meta answered `File` |
| store::a_tmp_file_already_there_fails_the_delivery_naming_it | H | Failure path: tmp name taken. | `maildir_entry_store`: create answered `AlreadyExists` |
| store::a_tmp_gone_is_created_and_the_write_asked_again | H | A missing tmp/ is made. | `maildir_entry_store`: create answered `NotFound` |
| store::the_message_reaches_the_host_without_a_copy | H | The written bytes are the given buffer. | `maildir_entry_store`: pointer of the yielded `FsFileWriteParams` bytes |
| store::a_write_failing_removes_the_tmp_file | H | Failure path: write fails. | `maildir_entry_store`: write answered a failure |
| store::a_sync_failing_removes_the_tmp_file | H | Failure path: sync fails. | `maildir_entry_store`: file sync answered a failure |
| store::a_rename_failing_removes_the_tmp_file | H | Failure path: rename fails. | `maildir_entry_store`: rename answered a failure |
| store::a_tmp_file_that_cannot_be_removed_keeps_the_error_of_the_delivery | H | The first error wins over the cleanup's. | `maildir_entry_store`: removal answered a failure |
| store::an_interrupted_sync_or_rename_leaves_the_tmp_file | H | Failure path: interruption skips the cleanup. | `maildir_entry_store`: sync or rename answered `Interrupted` |
| store::an_interrupted_removal_of_the_tmp_file_interrupts_the_delivery | H | Failure path: interrupted cleanup. | `maildir_entry_store`: removal answered `Interrupted` |
| store::a_delivery_into_tmp_renames_its_file_onto_itself | H | Delivery into tmp/ keeps its path. | `maildir_entry_store` with `MaildirSubdir::Tmp` |
| store::the_name_is_made_of_the_answers_alone | U | Name minting, through the coroutine because `mint_id` is `pub(crate)`. | `mint_id` (src/entry.rs) |
| store::the_name_takes_the_separator_of_its_maildir | U | Same. | `mint_id` with `;` |
| store::a_hostname_adds_no_path_segment_nor_info_section_to_the_name | U | Same. | `mint_id` with a hostile hostname |
| store::a_keyword_file_and_its_entry_share_a_name_in_turn | H | Keyword file then entry minted in turn. | `maildir_entry_store` with `dovecot_keywords` |
| store::a_maildir_without_tmp_fails_the_delivery_naming_the_path | H | Failure path: tmp/ cannot be made. | `maildir_entry_store`: directory create answered `NotFound` |
| store::a_tmp_that_cannot_be_made_fails_the_delivery_naming_it | H | Failure path: same, another error. | `maildir_entry_store`: directory create answered `PermissionDenied` |

### tests/flag.rs

| Test | Cat | Reason | Target |
|---|---|---|---|
| flags::an_experimental_info_section_carries_no_flag | U | Pure name parser. | `MaildirFlags::from`, `MaildirFlags::with_dovecot` (src/flag.rs) |
| flags::the_info_section_starts_at_the_separator_of_the_entry | U | Pure name parser. | `MaildirFlags::from`, `MaildirEntry::id` |
| flags::standard_letters_alone_without_a_table_or_a_header | U | Pure flag mapping. | `MaildirFlags::with_keywords` |
| flags::unknown_letters_are_dropped_without_a_table | U | Pure flag mapping. | `MaildirFlags::with_keywords` |
| flags::slot_letters_resolve_through_the_table | U | Pure flag mapping. | `MaildirFlags::with_keywords` |
| flags::header_keywords_join_the_letters | U | Pure flag mapping. | `MaildirFlags::with_keywords` |
| flags::both_conventions_compose | U | Pure flag mapping. | `MaildirFlags::with_keywords` |
| flags::a_size_extension_is_neither_a_letter_nor_a_slot | U | Pure name parser. | `MaildirFlags::with_keywords` |
| add::cur_subdir_renames_with_merged_flags | H | Rename target in cur/ (tree). | `maildir_flags_add` (src/flag/add.rs) |
| add::new_subdir_renames_into_cur | H | new/ to cur/ (tree). | `maildir_flags_add` |
| add::new_subdir_without_flags_returns_noop_ok | H | No rename for nothing (tree). | `maildir_flags_add` |
| add::flagged_new_entry_adds_flags_and_moves_to_cur | H | Suffixed new/ entry moves (tree). | `maildir_flags_add` |
| add::adding_an_existing_new_flag_leaves_the_entry_untouched | H | No rename for a flag already there (tree). | `maildir_flags_add` |
| add::full_basename_uses_logical_id_once | H | Full name as id (tree). | `maildir_flags_add` |
| add::tmp_subdir_returns_noop_ok | H | tmp/ entries untouched (tree). | `maildir_flags_add` |
| add::an_experimental_info_section_is_refused_not_rewritten | H | Failure path: foreign info refused (tree). | `maildir_flags_add` |
| add::a_keyword_without_dovecot_keywords_is_dropped | H | No keyword-file request with the option off (tree). | `maildir_flags_add` |
| remove::new_subdir_returns_noop_ok | H | No rename (tree). | `maildir_flags_remove` (src/flag/remove.rs) |
| remove::flagged_new_entry_removing_last_flag_stays_new_with_plain_name | H | Rename within new/ (tree). | `maildir_flags_remove` |
| remove::flagged_new_entry_preserves_remaining_flags_in_cur | H | Rename into cur/ (tree). | `maildir_flags_remove` |
| remove::full_basename_uses_logical_id_once | H | Full name as id (tree). | `maildir_flags_remove` |
| set::cur_subdir_renames_with_the_new_flags | H | Rename target (tree). | `maildir_flags_set` (src/flag/set.rs) |
| set::cur_subdir_replaces_the_letters_the_set_does_not_name | H | Letters replaced (tree). | `maildir_flags_set` |
| set::new_subdir_renames_into_cur | H | new/ to cur/ (tree). | `maildir_flags_set` |
| set::new_subdir_without_flags_returns_noop_ok | H | No rename (tree). | `maildir_flags_set` |
| set::flagged_new_entry_set_empty_clears_suffix_and_stays_new | H | Rename within new/ (tree). | `maildir_flags_set` |
| set::full_basename_uses_logical_id_once | H | Full name as id (tree). | `maildir_flags_set` |
| set::tmp_subdir_returns_noop_ok | H | tmp/ untouched (tree). | `maildir_flags_set` |

### tests/maildir.rs

| Test | Cat | Reason | Target |
|---|---|---|---|
| create::fs_creates_nested_subdirs | H | Directories created (tree). | `maildir_create` (src/maildir/create.rs) |
| create::maildirpp_flattens_logical_hierarchy_with_dots | H | Maildir++ path (tree). | `maildir_create` |
| create::empty_name_targets_store_root | H | Root as target (tree). | `maildir_create` |
| create::the_subdirectories_of_a_maildir_are_refused_in_the_fs_layout | H | Refusal before any request (tree). | `maildir_create` |
| create::paths_leaving_the_root_are_refused | H | Refusal before any request (tree). | `maildir_create` |
| create::a_directory_failing_stops_the_creation_naming_it | H | Failure path: directory create fails. | `maildir_create`: create answered a failure |
| delete::fs_removes_resolved_path | H | One removal. | `maildir_delete` (src/maildir/delete.rs) |
| delete::maildirpp_removes_dotted_flat_path | H | Children removed along. | `maildir_delete`: root read answered dotted names |
| delete::the_root_and_paths_leaving_it_are_refused | H | Refusal before any request. | `maildir_delete` |
| delete::the_subdirectories_of_a_maildir_are_refused_in_the_fs_layout | H | Refusal in fs layout, accepted in Maildir++ (partly tree). | `maildir_delete` |
| list::empty_root_returns_empty | H | Walk requests (tree). | `maildir_list` (src/maildir/list.rs) |
| list::root_is_a_maildir_returns_root | H | Root detection (tree). | `maildir_list` |
| list::fs_recurses_into_nested_subfolders | H | Recursion (tree). | `maildir_list` |
| list::fs_skips_dotted_children | H | Filter (tree). | `maildir_list` |
| list::fs_reads_only_the_children_that_are_directories | H | Filter (tree). | `maildir_list` |
| list::maildirpp_keeps_only_dotted_children_no_recursion | H | Maildir++ walk (tree). | `maildir_list` |
| list::cur_new_tmp_are_not_candidates | H | Filter (tree). | `maildir_list` |
| list::an_unreadable_folder_is_returned_and_probed | H | Failure path: read fails, folder reported. | `maildir_list`: read answered `PermissionDenied` |
| list::a_link_to_a_folder_reached_is_skipped | H | Loop guard on canonical paths. | `maildir_list`: canonicalize answered a reached path |
| list::a_folder_gone_when_read_is_no_failure | H | Race: folder gone. | `maildir_list`: read answered `NotFound` |
| list::an_interruption_ends_the_walk | H | Failure path: interruption. | `maildir_list`: read answered `Interrupted` |
| load::a_maildir_loads_with_the_separator_of_its_store | H | Separator carried (tree). | `maildir_load` (src/maildir/load.rs) |
| load::a_subdirectory_that_cannot_be_searched_is_no_missing_one | H | Failure path: permission vs missing. | `maildir_load`: meta answered `PermissionDenied`, then `NotFound` |
| rename::fs_resolves_both_sides | H | One rename. | `maildir_rename` (src/maildir/rename.rs) |
| rename::maildirpp_flattens_both_sides | H | Maildir++ paths. | `maildir_rename` |
| rename::maildirpp_renames_the_children_along | H | Children renamed along. | `maildir_rename` |
| rename::maildirpp_refuses_a_child_landing_on_an_existing_folder | H | Failure path: collision before any rename. | `maildir_rename` |
| rename::the_root_and_paths_leaving_it_are_refused_on_either_side | H | Refusal before any request. | `maildir_rename` |
| rename::the_subdirectories_of_a_maildir_are_refused_in_the_fs_layout | H | Refusal in fs layout (partly tree). | `maildir_rename` |

### tests/path.rs

| Test | Cat | Reason | Target |
|---|---|---|---|
| path::maildir_path_components_skips_empties | U | Pure path. | `MaildirPath::components` (src/path.rs) |
| path::maildir_path_empty_is_root | U | Pure path. | `MaildirPath` |
| path::only_a_path_below_the_root_names_a_folder | U | Pure check. | `MaildirPath::names_folder` |
| path::join_inserts_separator | U | Pure path. | `MaildirFsPath::join` |
| path::join_on_empty_skips_separator | U | Pure path. | `MaildirFsPath::join` |
| path::join_normalises_trailing_separator | U | Pure path. | `MaildirFsPath::join` |
| path::file_name_returns_last_segment | U | Pure path. | `MaildirFsPath::file_name` |
| path::parent_returns_path_without_last_segment | U | Pure path. | `MaildirFsPath::parent` |
| path::with_file_name_replaces_last_segment | U | Pure path. | `MaildirFsPath::with_file_name` |
| path::strip_prefix_removes_leading_separator | U | Pure path. | `MaildirFsPath::strip_prefix` |
| path::components_skips_empties | U | Pure path. | `MaildirFsPath::components` |
| store::resolve_fs_empty_is_root | U | Pure mapping. | `MaildirStore::resolve` (src/store.rs) |
| store::resolve_fs_nested | U | Pure mapping. | `MaildirStore::resolve` |
| store::resolve_maildirpp_flat_dotted | U | Pure mapping. | `MaildirStore::resolve` |
| store::resolve_maildirpp_empty_is_root | U | Pure mapping. | `MaildirStore::resolve` |
| store::only_the_fs_layout_reserves_the_subdirectory_names | U | Pure check. | `MaildirStore::names_folder` |
| store::a_store_off_the_colon_takes_no_backslash_in_a_folder_name | U | Pure check. | `MaildirStore::names_folder` |
| store::the_root_and_the_folders_below_it_are_maildirs | U | Pure check. | `MaildirStore::names_maildir` |
| store::relative_fs_round_trip | U | Pure mapping. | `MaildirStore::relative` |
| store::relative_maildirpp_round_trip | U | Pure mapping. | `MaildirStore::relative` |
| store::relative_outside_store_is_none | U | Pure mapping. | `MaildirStore::relative` |

### On-disk binaries

"Twin missing" names the hand-driven unit test to add beside the I test; "hand twin" names the one that exists.

| File | Test | Cat | Reason | Target |
|---|---|---|---|---|
| delivery_guards.rs | a_unique_given_twice_never_replaces_the_first_delivery | D | The final-name check is the coroutine's; the disk only answers a meta. | delete; entry.rs store::a_name_taken_fails_the_delivery_and_removes_the_tmp_file |
| delivery_guards.rs | a_copy_or_a_move_onto_a_name_taken_fails_and_keeps_both | D | Same for copy and move. | delete; entry.rs copy::a_name_taken_in_the_target_fails_the_copy_and_removes_the_tmp_file, move::a_name_taken_in_the_target_fails_the_move_before_the_rename |
| delivery_guards.rs | a_transfer_of_unnamed_letters_reads_no_target_keyword_file | I | OS: a 000-mode target table is the tripwire a real read would trip. | keep; twin missing: `maildir_entry_copy`, `maildir_entry_move` ask nothing of B/dovecot-keywords |
| delivery_guards.rs | a_tmp_pruned_after_load_is_made_again_by_a_delivery | I | OS: io-fs-std must report a missing tmp/ as `NotFound` for the coroutines to make it again, which the hand twins assume. | keep; hand twins entry.rs store::a_tmp_gone_is_created_and_the_write_asked_again, copy::a_target_tmp_gone_is_created_before_the_copy, dovecot.rs store::a_tmp_gone_is_created_before_the_file_is_written |
| delivery_guards.rs | a_delivery_failing_at_its_rename_leaves_tmp_empty | I | OS: a rename the kernel refuses (cur/ in mode 555) reaches the cleanup. | keep; hand twins entry.rs store::a_rename_failing_removes_the_tmp_file, copy::a_rename_failing_removes_the_tmp_file |
| entry_kinds.rs | a_listing_keeps_the_regular_files_alone | D | Kind filter of a listing; the kind contract on disk is pinned by the link test below. | delete; entry.rs list::a_listing_keeps_the_files_and_costs_one_read_of_each_subdirectory |
| entry_kinds.rs | a_link_counts_as_what_it_points_to | I | OS: real symlinks, io-fs-std reports a link with its target's kind as the coroutines assume. | keep |
| entry_kinds.rs | many_ids_are_located_at_once | D | Batch locate. | delete; entry.rs locate_many::each_id_resolves_as_it_does_alone |
| entry_lookup.rs | listed_plain_and_suffixed_entries_round_trip_without_mutation | I | OS: list, get and locate agree on one real store and change no file. | keep |
| entry_lookup.rs | overlapping_and_prefix_ids_resolve_only_exact_entries | D | Exact match only. | delete; entry.rs locate::prefix_cur_candidate_is_not_a_match, locate::not_found_returns_error |
| entry_lookup.rs | delete_exact_id_leaves_prefix_neighbor_untouched | D | Exact match, then removal. | delete; entry.rs locate::prefix_cur_candidate_is_not_a_match, delete::the_located_file_is_removed |
| entry_lookup.rs | matching_directory_is_not_a_message_file | D | Kind filter of a locate. | delete; entry.rs locate::candidates_that_are_no_files_are_skipped |
| entry_lookup.rs | full_basename_reads_and_flagged_new_entries_keep_their_identity | D | Full name and suffixed new/ lookups. | delete; entry.rs locate::exact_complete_basename_and_stale_suffix_are_handled_exactly, locate::suffixed_new_is_found_by_logical_id_with_flags, flag.rs add::full_basename_uses_logical_id_once |
| entry_lookup.rs | traversal_input_cannot_read_a_sibling_fixture | D | Traversal refused before any request. | delete; entry.rs locate::invalid_inputs_fail_before_yielding |
| entry_lookup.rs | prefix_failures_do_not_mutate_any_message_or_destination | I | OS: six mutating commands on a prefix-only real store leave every file as it was. | keep; twin missing: `maildir_entry_delete`, `_copy`, `_move`, `maildir_flags_add`, `_remove`, `_set` stop at `NotFound` before any write |
| entry_lookup.rs | exact_copy_and_move_find_flagged_new_entries | I | OS: a suffixed new/ entry copied and moved, read back from the target. | keep; twin missing: `maildir_entry_copy`, `maildir_entry_move` with `None` and `Some(Cur)` |
| flag_fixes.rs | adding_a_flag_moves_the_entry_out_of_new | D | new/ to cur/ on a flag. | delete; flag.rs add::new_subdir_renames_into_cur |
| flag_fixes.rs | removing_an_absent_flag_leaves_the_entry_in_new | D | No rename. | delete; flag.rs remove::new_subdir_returns_noop_ok |
| flag_fixes.rs | a_flag_write_replaces_no_other_entry | I | OS: two real files under one unique name, the second survives a flag write on the first. | keep; twin missing: `maildir_flags_add`, meta of cur/abc:2,S answered `File`, `AlreadyExists`, no rename |
| integration.rs | end_to_end | I | OS: every command in sequence on a real store. | keep |
| keyword_file.rs | a_new_keyword_keeps_the_lines_beyond_the_letters | D | Rewrite keeps far lines. | delete; dovecot.rs store::the_lines_beyond_the_letters_are_kept_in_place |
| keyword_file.rs | a_file_that_does_not_parse_is_not_rewritten | I | OS: the malformed table stays byte for byte after a delivery and a flag add. | keep; twin missing: `maildir_entry_store`, `maildir_flags_add`, table read answered malformed, no rename, tmp file removed |
| keyword_file.rs | a_file_holding_a_stray_line_still_names_its_keywords | U | Lenient parse. | `parse_dovecot_keywords` with a stray line |
| keyword_file.rs | a_copy_into_a_file_that_does_not_parse_delivers_nothing | I | OS: nothing lands in the target when its table is malformed. | keep; twin missing: `maildir_entry_copy`, `maildir_entry_move` |
| keyword_file.rs | a_copy_out_of_a_file_that_cannot_be_read_delivers_nothing | I | OS: a 000-mode source table, the real `PermissionDenied`. | keep; twin missing: `maildir_entry_copy`, `maildir_entry_move`, source table read answered `PermissionDenied` |
| keyword_file.rs | a_keyword_differing_by_case_takes_the_slot_the_file_names | D | Case-insensitive slot lookup. | delete; dovecot.rs utils::a_name_is_found_whatever_its_case |
| keyword_fixes.rs | add_flag_preserves_dovecot_keyword | I | OS: store, flag add, read back through the table. | keep; twin missing: `maildir_flags_add` with `dovecot_keywords` |
| keyword_fixes.rs | remove_one_keyword_leaves_the_other | I | OS: same with a removal. | keep; twin missing: `maildir_flags_remove` with `dovecot_keywords` |
| keyword_fixes.rs | normal_keyword_round_trips_via_dovecot | I | OS: store then read back through the table. | keep |
| keyword_fixes.rs | normal_keyword_round_trips_via_header | U | Header written then parsed; the on-disk half is keyword_reads.rs `header_keywords_resolve_on_read`. | `inject_keywords` (src/entry/headers.rs, `pub(crate)`) then `extract_keywords_header` |
| keyword_fixes.rs | keyword_with_separator_is_dropped_not_corrupted | U | Header injection drops a keyword holding the separator. | `inject_keywords` |
| keyword_fixes.rs | size_extensions_are_not_flags | U | Pure name parser, no disk. | `MaildirFlags::from`; merge with flag.rs flags::a_size_extension_is_neither_a_letter_nor_a_slot |
| keyword_fixes.rs | size_extensions_do_not_resolve_as_dovecot_keywords | U | Pure name parser, no disk. | `MaildirFlags::with_dovecot` |
| keyword_fixes.rs | removing_an_absent_keyword_leaves_the_sidecar_alone | I | OS: the table file is not rewritten. | keep; twin missing: `maildir_flags_remove`, no keyword-file write asked |
| keyword_reads.rs | keywords_stay_unread_while_both_options_are_off | I | OS: letters and header on disk ignored with the options off. | keep; twin missing: `maildir_entry_read_many` asks no table |
| keyword_reads.rs | dovecot_slot_letters_resolve_on_read | I | OS: store then read back. | keep |
| keyword_reads.rs | header_keywords_resolve_on_read | I | OS: same through the header. | keep |
| keyword_reads.rs | every_read_path_resolves_alike | I | OS: read, read_many and get on one store. | keep; twin missing: `maildir_entry_read`, `maildir_entry_read_many`, `maildir_entry_get` each ask the table |
| keyword_reads.rs | each_mailbox_reads_its_own_table | I | OS: two Maildirs, two tables. | keep; twin missing: `maildir_entry_read_many` asks the table at its own Maildir's path |
| keyword_reads.rs | an_unreadable_sidecar_leaves_the_mailbox_readable | I | OS: a 000-mode table, the real `PermissionDenied`. | keep; twin missing: `maildir_entry_read_many`, table read answered `PermissionDenied` |
| keyword_reads.rs | a_missing_sidecar_leaves_the_mailbox_readable | I | OS: no table file. | keep; twin missing: `maildir_entry_read_many`, table meta answered `NotFound` |
| list_sidecars.rs | a_store_holding_plain_files_beside_its_folders_lists | D | Plain files skipped by the walk. | delete; maildir.rs list::fs_reads_only_the_children_that_are_directories |
| name_guards.rs | creating_a_reserved_name_leaves_the_parent_maildir_alone | D | Refused before any request. | delete; maildir.rs create::the_subdirectories_of_a_maildir_are_refused_in_the_fs_layout, create::paths_leaving_the_root_are_refused |
| name_guards.rs | deleting_or_renaming_a_reserved_name_keeps_the_messages | D | Refused before any request. | delete; maildir.rs delete::the_subdirectories_of_a_maildir_are_refused_in_the_fs_layout, rename::the_subdirectories_of_a_maildir_are_refused_in_the_fs_layout, rename::the_root_and_paths_leaving_it_are_refused_on_either_side |
| name_guards.rs | loading_a_reserved_name_or_a_path_leaving_the_root_is_refused | C | Refused before any request, so the disk plays no part; no hand-driven test of `maildir_load` covers it, only `names_maildir`. | hand-driven `maildir_load` (src/maildir/load.rs): the first resume completes with `NotAFolder`; delete the on-disk test |
| name_guards.rs | maildirpp_takes_the_subdirectory_names_as_folder_names | D | Maildir++ accepts the three names. | delete; path.rs store::only_the_fs_layout_reserves_the_subdirectory_names, maildir.rs delete and rename `the_subdirectories_of_a_maildir_are_refused_in_the_fs_layout` (Maildir++ half) |
| name_guards.rs | a_keyword_holding_a_line_break_adds_no_slot_to_the_keyword_file | D | No slot for a line break. | delete; dovecot.rs utils::allocate_refuses_a_keyword_that_would_not_read_back |
| name_guards.rs | a_keyword_holding_a_line_break_adds_no_header_to_the_message | U | Header injection drops CR LF keywords. | `inject_keywords` |
| separator.rs | a_store_writes_and_reads_its_own_separator | I | OS: store, list, flag, copy and get with `;` on a real store. | keep |
| separator.rs | a_name_is_split_at_the_separator_of_its_store_alone | I | OS: real names holding `;` and `:`. | keep; twin missing: `maildir_entry_locate` on a `;` and a `:` Maildir |
| separator.rs | a_store_off_the_colon_takes_no_backslash_nor_colon_in_a_name | D | Backslash rules. | delete; path.rs store::a_store_off_the_colon_takes_no_backslash_in_a_folder_name, entry.rs locate::a_backslash_is_a_valid_basename_on_the_colon |
| skip_sync.rs | a_delivery_completes_with_and_without_the_flushes | F | Runs on the fake `FsUnsynced`. A delivery whose syncs are acknowledged is a hand-driven test already. | delete; covered by entry.rs store::full_flow_returns_ok (question 4 on the demonstration it carries) |
| store_guards.rs | deleting_or_renaming_the_root_leaves_the_store_whole | D | Refused before any request. | delete; maildir.rs delete::the_root_and_paths_leaving_it_are_refused, rename::the_root_and_paths_leaving_it_are_refused_on_either_side |
| store_guards.rs | a_copy_names_its_keywords_through_the_target_table | I | OS: letters remapped through a real target table, which is extended on disk. | keep; twin missing: `maildir_entry_copy`, `maildir_entry_move` with two tables |
| store_guards.rs | a_copy_without_dovecot_keywords_keeps_the_letters | I | OS: letters copied as they are. | keep; twin missing: `maildir_entry_copy` with the option off |
| store_guards.rs | a_symlink_back_to_an_ancestor_lists_nothing_twice | I | OS: real symlink loops through io-fs-std's canonical paths. | keep; hand twin maildir.rs list::a_link_to_a_folder_reached_is_skipped |
| store_guards.rs | an_unreadable_entry_among_three_is_returned_with_its_error | I | OS: a 000-mode entry, the real `PermissionDenied`. | keep; hand twin entry.rs read::an_unreadable_entry_is_returned_and_the_rest_read |
| store_guards.rs | a_folder_whose_mode_forbids_reading_is_returned_with_its_error | I | OS: a 000-mode folder, the real `PermissionDenied`. | keep; hand twin maildir.rs list::an_unreadable_folder_is_returned_and_probed |
| store_guards.rs | a_flag_write_keeps_an_experimental_info_section | D | Foreign info refused. | delete; flag.rs add::an_experimental_info_section_is_refused_not_rewritten |
| store_guards.rs | loading_an_unsearchable_folder_names_the_permission_error | I | OS: a folder the kernel refuses to search is no missing subdirectory. | keep, gated `#[cfg(unix)]` (it uses `std::os::unix` without the gate its neighbours carry); hand twin maildir.rs load::a_subdirectory_that_cannot_be_searched_is_no_missing_one |
| store_guards.rs | a_maildirpp_rename_or_delete_takes_the_children_along | I | OS: the only test renaming and deleting a Maildir++ tree for real (integration.rs is fs layout only). | keep; hand twins maildir.rs rename::maildirpp_renames_the_children_along, rename::maildirpp_refuses_a_child_landing_on_an_existing_folder, delete::maildirpp_removes_dotted_flat_path |

## Test code

### In production files

None. src/ holds no `#[cfg(test)]` item outside the test module closing src/flag.rs (lines 390-400), no scripted module, no test-only constructor, variant or constant. Three public items are used by tests alone (`MaildirFsPath::with_file_name` in src/path.rs, `MaildirStore::relative` in src/store.rs, `MaildirFlag::as_keyword` in src/flag.rs): documented library API, not test code; they stay.

### Fakes in tests/

| File | Lines | What | Fate |
|---|---|---|---|
| tests/scripted/mod.rs | 412-464 (53) | `pub mod fs`, `ScriptedFs`: an `app::Module` serving `Fs` (blocking and async) from a closure | deleted with tests/client.rs |
| tests/client.rs | 31-74 (44) | `blocking` and `futures` catalogues over `ScriptedFs`, `answer`, `session`, `block_on` | deleted with the file |
| tests/skip_sync.rs | 22-65 (44) | `unsynced` (`FsUnsynced`, io-fs-std with the flushes acknowledged unflushed) and the `skipping` catalogue | deleted with the file, or moved to examples/ (question 4) |

### Hand drivers in tests/ (not fakes)

| File | Lines | What | Fate |
|---|---|---|---|
| tests/scripted/mod.rs | 1-213, 296-410 (328) | request vocabulary, `script`, `run`, `host` (the pump loop), the `FsYield` to `Ask` and `Reply` to `FsOutput` mapping, `unique` | Q6: stays in tests/, or moves down with the H tests (copied per test module, or once per crate) |
| tests/scripted/mod.rs | 214-295 (82) | `tree`, `tree_kind`, `tree_entries`: answers computed from an in-memory listing | same; question 2 |
| tests/on_disk/mod.rs | 1-31 (31) | `OnDisk`, the real catalogue | stays for the I tests |

## Integration gaps (ruling 8)

1. `MaildirRunAsync` against a real filesystem: no test. io-fs-std serves `Serve` only (src/lib.rs line 491), no `ServeAsync`, so no `app_async!` catalogue over the real host exists. Fills once io-fs-std serves async catalogues (its own change), as one I test of the async commands on a temporary store.
2. A Maildir++ store created and listed on disk: integration.rs `end_to_end` runs the fs layout only; Maildir++ reaches the disk only through store_guards.rs rename and delete. Fill with a Maildir++ pass of `end_to_end` (create, list, store, rename, delete) on a temporary store.
3. A tmp file already there on disk: entry.rs store::a_tmp_file_already_there_fails_the_delivery_naming_it assumes io-fs-std answers a `CreateNew` on an existing path with `AlreadyExists`; no on-disk test checks it. Fill with one I test leaving a file at the tmp name of a repeated unique.
4. Interoperability with a real Maildir peer: the `dovecot-keywords` table, the info separator and the Maildir++ naming are only read back by the crate itself. A Dovecot container (a real IMAP server on a Maildir store) would be the real peer: deliver and flag through io-maildir, read through IMAP, and the reverse. The family's containers (Stalwart, Radicale, maddy, 3proxy) hold no Maildir store, so this needs a new container (question 5).

Not fillable on the OS, left to the hand-driven tests: an interrupted request (`Interrupted` answers), a directory changing between two reads (the rename races of list, locate and locate_many), a sync that fails, a cleanup that fails.

## Owner questions

1. Answered by ruling 2: a temporary directory over io-fs-std is integration. The first inventory's 28 on-disk D rows were re-read under it: 6 of them stay as I because their outcome rests on what the OS does (an error kind, a mode bit, a Maildir++ rename) and 1 (skip_sync.rs) is F, which also answers its question 6 (the errno mapping stays tested in io-maildir). Confirm the sorting rule written above the per-binary table.
2. `tree` (82 lines) is a hand driver under the correction, but it hides the requests the H tests answer (a second read of a directory moves to the next tree). If Q6 moves the H tests down, keep `tree` as an answering function in the test modules that need it (entry list, locate and locate_many; flag add, remove and set; maildir create, list and load), or spell the answers as explicit steps? The first keeps about 57 tests short; the second makes the read-again races explicit.
3. Q6, pending in io-free: the 111 H tests and their 328-line driver (plus `tree`) move down to src/, copied per test module or kept once per crate, or stay in tests/. Nothing in tasks moves them before the ruling.
4. tests/skip_sync.rs is the only demonstration of the client spec's "whether the flushes reach the disk being its filesystem module's choice". Delete with its F test, or move `FsUnsynced` to examples/ (an example is not a test, so it is no fake under tests-002)?
5. Add a Dovecot container for gap 4, or leave the Maildir interop untested against a real peer?
6. The 18 I tests whose decision has no hand-driven twin get one (tasks): the decision is then covered twice, once by hand and once on the disk. Accept, or let the I test alone carry it?
7. cairn/spec/testing.md (its three requirements) and the client spec's scenarios "Commands on a catalogue" and "Commands as futures" describe the scripted layout and the fake catalogues: the delta rewrites them, after Q6. CONTRIBUTING.md line 19 too ("scripted modules").
