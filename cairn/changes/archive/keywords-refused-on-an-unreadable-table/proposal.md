---
cairn: change
id: keywords-refused-on-an-unreadable-table
status: landed
created: 2026-12-01
---

# A transfer refused when the source's keyword table cannot be read

## Why

Found by the io-pim trial of 2026-12-01 (branch `io-pim`), then reproduced the same day with the committed Himalaya on a scratch store: a message named `...:2,Scd` (seen, `$Important`, `$Junk`), moved while the source's `dovecot-keywords` was unreadable, landed as `...:2,S`, the command answering one message moved and exiting 0. With the table readable the same move lands it as `...:2,Sab` and writes both keywords in the target's table. With `dovecot_keywords` set, `MaildirClient::copy` and `move` (src/client.rs) read the keywords of an entry through the source's `dovecot-keywords` table to set them again by name in the target. They load that table with `keyword_table`, which is written for reads: a table that cannot be loaded is a warning and an empty table. For a transfer that means every keyword letter of the entry resolves to nothing, and the entry lands in the target with its keywords gone, the command succeeding.

## What

A copy or a move of an entry carrying keyword letters loads the source's table with the failing loader (`load_dovecot_keywords`), as the target's is: a table that cannot be read refuses the transfer before the entry is touched. A read keeps degrading to unresolved keywords, a mailbox staying readable whatever state its sidecar is in. An entry carrying no keyword letter is transferred as today, the table not read.
