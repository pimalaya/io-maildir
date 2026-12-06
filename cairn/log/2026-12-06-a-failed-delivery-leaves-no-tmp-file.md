---
cairn: log
change: a-failed-delivery-leaves-no-tmp-file
landed: 2026-12-06
---

# A failed delivery leaves no tmp file

The audit of `coroutine-v2` of 2026-12-06 found that a write going through a file under `tmp/` removed it when the write, the copy of the bytes or the probe of the final name failed, and left it behind when the flush of the file or the rename did. Three coroutines stage a file there, `maildir_entry_store`, `maildir_entry_copy` and `maildir_dovecot_store`, and no other: `maildir_entry_move`, `maildir_flags_add` and `maildir_flags_set` reach the last one when they allocate keyword slots, a move itself staging nothing.

In src/coroutine.rs, `file_sync`, which only ever flushed a file under `tmp/`, is now `tmp_file_sync` and removes the file when the flush fails; `tmp_replace` renames the file over its target and removes it when the rename fails, `tmp_rename` ending with it after its probe and `maildir_dovecot_store` calling it in place of the bare `rename`. The removal is still `tmp_discard`: a removal failing is logged and the operation fails with the error of the flush or the rename, and a file already gone is now quiet, since a rename failing with `NotFound` is often that file missing. An interrupted flush or rename asks no removal, and an interrupted removal ends the operation interrupted, as on the paths that removed the file before. No public item changed; a host answers one more `FsFileRemove` after a flush or a rename it failed.

Tests, with the scripted host: `a_sync_failing_removes_the_tmp_file`, `a_rename_failing_removes_the_tmp_file` and `a_tmp_file_that_cannot_be_removed_keeps_the_error_of_the_delivery` (`_of_the_copy`, `_of_the_store`) in src/entry/store.rs, src/entry/copy.rs and src/dovecot/store.rs, plus the two on the interruption in src/entry/store.rs. Ten of the eleven failed on the code before with `never asked: [FileRemove(..)]`; `an_interrupted_sync_or_rename_leaves_the_tmp_file` passed there too and pins what must not change. On a real filesystem, `a_delivery_failing_at_its_rename_leaves_tmp_empty` (tests/delivery_guards.rs) stores, then copies, into a `cur/` that forbids writing: on the code before, `tmp/` held the stray file after the store.

Capabilities moved: delivery ("A failed delivery leaves no file under tmp/" added), flags ("The keyword file is rewritten whole or not at all" names the removal).
