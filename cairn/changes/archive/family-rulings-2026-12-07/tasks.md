---
cairn: tasks
change: family-rulings-2026-12-07
---

- [x] Baseline: 166 unit, 62 integration and 19 doc tests pass; 55 guard hits
- [x] Ruling 1: scripted host to tests/scripted/mod.rs, public-API tests to tests/dovecot.rs, tests/entry.rs, tests/flag.rs, tests/maildir.rs, tests/path.rs and tests/client.rs; the private `has_foreign_info` assertions kept in src/flag.rs
- [x] Ruling 3: src/client.rs split into client/error.rs and client/std.rs, doc examples, example and tests on the new paths
- [x] Ruling 5: module headers, item order of src/coroutine.rs, src/flag.rs, src/maildir.rs, src/store.rs and the scripted host; guard exits 0
- [x] Gates: tests, clippy, feature checks, docs, cairn/verify.sh, guard, cargo fmt
- [x] Delta folded into cairn/spec/client.md and cairn/spec/testing.md, log written, CHANGELOG updated
