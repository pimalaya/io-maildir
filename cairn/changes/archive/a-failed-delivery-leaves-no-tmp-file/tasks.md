---
cairn: tasks
change: a-failed-delivery-leaves-no-tmp-file
---

# Tasks

- [x] Tests first, with the scripted host, in src/entry/store.rs, src/entry/copy.rs and src/dovecot/store.rs: `a_sync_failing_removes_the_tmp_file`, `a_rename_failing_removes_the_tmp_file` and `a_tmp_file_that_cannot_be_removed_keeps_the_error_of_the_delivery` (`_of_the_copy`, `_of_the_store`). Seen failing on the code before, all nine: `never asked: [FileRemove("root/tmp/1.#4M2P3.host")]`.
- [x] Tests in src/entry/store.rs for the interruption: `an_interrupted_sync_or_rename_leaves_the_tmp_file` (passing before too, it pins what must not change) and `an_interrupted_removal_of_the_tmp_file_interrupts_the_delivery` (failing before, no removal being asked).
- [x] Test on a real filesystem, `a_delivery_failing_at_its_rename_leaves_tmp_empty` (tests/delivery_guards.rs, Unix): a store, then a copy, into a `cur/` that forbids writing. Seen failing on the code before, on a scratch copy of it: `assertion failed: names(&root.join("B/tmp")).is_empty()`.
- [x] src/coroutine.rs: `tmp_file_sync` in place of `file_sync`, `tmp_replace`, `tmp_rename` ending with it, `tmp_discard` quiet on a file already gone.
- [x] `maildir_entry_store`, `maildir_entry_copy` and `maildir_dovecot_store` call them; their docs say the file is removed.
- [x] CHANGELOG under Fixed, the delta folded into cairn/spec/delivery.md and cairn/spec/flags.md, the log entry.
