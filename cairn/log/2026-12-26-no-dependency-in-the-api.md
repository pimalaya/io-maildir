---
cairn: log
change: no-dependency-in-the-api
landed: 2026-12-26
---

# No dependency in the API

The audit before the merge listed every type of another crate the public API names: each one makes a breaking release of that crate one of this one.

- The features `parser` and `serde` are gone with `MaildirFullEntry::parsed` and `MaildirFullEntry::headers`: they gave types of mail-parser, which no application of the family reads any more.
- Six helpers editing a header block or a dovecot keyword file were public for the crate itself.

Capabilities touched: client.
