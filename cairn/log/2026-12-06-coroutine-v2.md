---
cairn: log
change: coroutine-v2
landed: 2026-12-06
---

# io-maildir onto io-free

Wave 3 of io-free's cairn/changes/family-migration (owner rulings 2 and 3 of 2026-12-05) and the family alignment of 2026-12-06 (io-free cairn/changes/family-alignment, rulings 10, 11 and 13): the crate moves onto io-free, where a coroutine is a plain `async fn` and the host answers requests through a pump, on branch `coroutine-v2`.

## What landed

- Every coroutine is an `async fn(io, ..)` bounded by `coroutine::MaildirIo`, asking the requests of io-free's filesystem group, one path per request. `MaildirCoroutine`, `MaildirYield`, `MaildirReply`, `MaildirCoroutineState`, `MaildirFileKind`, `maildir_try!` and every `UnexpectedArg` variant are gone. A failed request ends a coroutine with a `MaildirFsError` naming the path, unless the coroutine gives it a meaning; an interruption always ends it.
- The inputs of a unique name (`WantsTime`, `WantsPid`, `WantsCounter`, `WantsHostname`) are one parameter, `entry::MaildirUnique`, with no default; `MaildirUnique::draw` (`std`) reads them from the process.
- What 0.5.0's `MaildirClient` did with `std::fs` is coroutines: `maildir_load`, `maildir_entry_delete`, `maildir_entry_read`, `maildir_entry_read_many`, `maildir_entry_read_readable`, and the folder walk inside `maildir_list`. Keyword header injection, dovecot slot allocation and lookup, keyword renaming on copy and move, and keyword resolution on read moved into the coroutines, driven by `options::MaildirOptions`.
- `client::MaildirClient` and `client::MaildirClientAsync` (feature `client`, `no_std`) carry every operation over `run`, `store`, `unique` and `options`; `client::MaildirClientStd` (feature `std`) answers every request with pimalaya-stream's `FsHost`, keeps `skip_sync` and the threaded `entry_read_many_par`.
- io-free and pimalaya-stream come by git pins on their `coroutine-v2` branches; the MSRV rises to 1.89.
- A scripted test host (src/coroutine/script.rs) replaces the hand-driven `resume` sequences; the integration tests run on `MaildirClientStd` over temporary directories.

Deliberate behaviour changes: the inputs of a unique name are given, not asked; every delivery creates its file under `tmp/` empty and new before filling it and probes the final name before the rename, so it never replaces an entry; a `tmp/` gone since the load is created again after the creation of the empty file failed with `NotFound`; a copy or a move renaming keyword letters delivers the entry under its new letters at once; a symbolic link to nothing is no entry gone (io-free reports it `Missing` with `link` set, where 0.5.0's client said `Other`); a directory read on a path whose parent is a file answers nothing (pimalaya-stream maps `ENOTDIR` to `NotFound`) where 0.5.0's client failed.

## Capabilities moved

- client: new cairn/spec/client.md, with "Every operation is a coroutine over the filesystem group" and "The client traits carry every operation".
- delivery: "A unique name minted per delivery" (given inputs, no replacement, the probe before the rename; the scenario where the same inputs named two entries alike gave way to one where the second fails with `AlreadyExists`), "A delivery reported done is flushed to stable storage" (six requests per store, the `tmp/` re-creation), and the copy-and-move id, store-root, subdirectory-name and Maildir++ rename requirements under the coroutine names.
- entry-lookup: lookup priority, directory-read kinds, names gone while read, and many identifiers from one read, counted in per-path requests; a dangling link is no entry gone.
- flags: the store separator (`MaildirClientStd::new`), keyword transfer through `MaildirOptions::dovecot_keywords`, the target's keyword file left unread when the source names none of the letters, and the keyword file written under a name minted from the call's `MaildirUnique`.
- listing: `maildir_list` and `maildir_entry_read_readable` return what they could not read, an interruption ending either; `maildir_load` names a subdirectory it cannot read the metadata of; a subdirectory replaced by a file reads as an empty one.

## Review findings fixed (fresh review, 2026-12-06)

- Finding 1: a repeated `MaildirUnique` replaced a delivered entry. `Default` removed; the `tmp/` file is created empty with `CreateNew`, then filled, and the final name probed with `FsPathMeta` before the rename of a store, a copy and a move. Regression tests in tests/delivery_guards.rs (`a_unique_given_twice_never_replaces_the_first_delivery`, `a_copy_or_a_move_onto_a_name_taken_fails_and_keeps_both`), both failing before the fix.
- Finding 2: a copy or move whose letters the source file names none of read the target's keyword file. `transfer_flags` returns before `dovecot_allocate` on an empty keyword list. Regression test `a_transfer_of_unnamed_letters_reads_no_target_keyword_file`, failing before the fix.
- Finding 4: a delivery failed when `tmp/` was pruned after the load. The store, the copy and the keyword-file write create `tmp/` once and their empty file again once; the retry never asks the write again, so no message is copied. Regression test `a_tmp_pruned_after_load_is_made_again_by_a_delivery`, failing before the fix; `entry::store::tests::the_message_reaches_the_host_without_a_copy` checks the host gets the caller's allocation.
- Finding 5: a file standing where `cur/` was reads as an empty subdirectory; stated in the spec, no code change.

## Tests

The sixteen `unexpected_reply_returns_error` tests are removed (a reply of the wrong kind cannot reach an `async fn`, io-free's driver panics first). Renamed: `a_listing_keeps_the_files_and_costs_one_read_of_each_subdirectory`, `a_complete_basename_costs_no_directory_read`, `any_number_of_ids_costs_one_read_of_each_subdirectory`; `a_folder_gone_when_read_is_no_failure` moved from `client::tests` to `maildir::list::tests`. Every other test of master keeps its name; tasks.md lists the tests added.

## Verification

`cargo fmt`, `cargo test --all-features`, clippy `-D warnings` on every feature set, rustdoc `-D warnings`, `--no-default-features` and `--no-default-features --features client`, as tasks.md records.

## Left open

- Finding 3 (a symbolic link renamed while read taken for a dangling one) is fixed in pimalaya-stream's `FsHost` directory read (52e718f), which this crate takes through its git pin: nothing to change here.
- Himalaya src/maildir and carillon move onto the trait pair in their own rounds (wave 4).
