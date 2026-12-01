---
cairn: tasks
change: keywords-refused-on-an-unreadable-table
---

# Tasks

- [x] A test copying and moving an entry with a keyword letter out of a Maildir whose `dovecot-keywords` cannot be read, failing first: the entry stays, the transfer fails (tests/keyword_file.rs).
- [x] `entry_keywords` loads the source's table with the failing loader.
- [x] CHANGELOG under Fixed, the delta folded into cairn/spec/flags.md, the log entry.
- [ ] Release; Himalaya takes it.
