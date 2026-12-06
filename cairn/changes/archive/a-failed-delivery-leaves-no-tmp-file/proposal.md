---
cairn: change
id: a-failed-delivery-leaves-no-tmp-file
status: landed
created: 2026-12-06
---

# A failed delivery leaves no tmp file

## Why

The audit of `coroutine-v2` of 2026-12-06 found that a write going through a file under `tmp/` removed that file on some failures only: a failed write (`tmp_file_write`), a failed copy of the bytes (`maildir_entry_copy`) and a final name taken (`tmp_rename`, through `path_free`). A failed flush of the file and a failed rename returned the error and left the file behind, in `maildir_entry_store`, `maildir_entry_copy` and `maildir_dovecot_store`, and so in every coroutine allocating keyword slots through the last one (`maildir_entry_move`, `maildir_flags_add`, `maildir_flags_set`). Each failed delivery then cost a stray file in `tmp/` that nothing of this crate removes, and a retry given the same `MaildirUnique` failed on it with `AlreadyExists`. The sibling io-vdir removes its temporary file on a failed rename.

## What

- src/coroutine.rs: `file_sync`, which only ever flushed a file under `tmp/`, becomes `tmp_file_sync` and removes the file when the flush fails. `tmp_replace` renames the file over its target and removes it when the rename fails; `tmp_rename` probes the final name, then ends with it, and `maildir_dovecot_store` calls it in place of the bare `rename`.
- The removal stays `tmp_discard`, a best effort: a removal failing is logged and the operation fails with the error that caused it. A file already gone is removed, and no longer logged: a rename failing with `NotFound` is often that file missing.
- An interruption keeps its meaning: an interrupted flush or rename asks no removal, the coroutine stopping at once, and an interrupted removal ends the operation interrupted, as it did on the three paths already removing the file.

No public item changes. A host sees one more request, `FsFileRemove` of the file under `tmp/`, after a flush or a rename it failed.
