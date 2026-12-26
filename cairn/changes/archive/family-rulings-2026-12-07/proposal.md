---
cairn: change
id: family-rulings-2026-12-07
status: landed
created: 2026-12-07
---

# The family rulings of 2026-12-07

## Why

The owner ruled on io-smtp on 2026-12-07 and carried several rulings to the whole family (io-free cairn/changes/family-migration, section "Owner rulings, 2026-12-07 (io-smtp review)"), io-smtp being the reference. Three reach io-maildir: the test layout (1), the client split (3) and the layout guard (5). The options rename (2) does not apply: io-maildir has no connect options. memchr (4) does not apply: io-maildir has no hand-rolled byte search.

## What

1. Tests: src/coroutine/script.rs moves to tests/scripted/mod.rs, and every test going through the public API moves to tests/, one submodule per source module in six new topical binaries (tests/dovecot.rs, tests/entry.rs, tests/flag.rs, tests/maildir.rs, tests/path.rs, tests/client.rs). The test of an experimental info section asserted the private `has_foreign_info` beside the public flags: its public assertions move, the private ones stay in src/flag.rs as a unit test of their own.
2. Client split, as io-smtp a148a84: src/client.rs keeps the traits macro, the two traits, `IO` and the default options; `MaildirClientError` moves to src/client/error.rs and `MaildirClientStd` with its pump to src/client/std.rs (`std` feature). No re-export. No client/connect.rs and no `connect` feature: a filesystem client opens no connection, so it has no runtime-free preparation to share with a future async client; such a client would add only its pump beside client/std.rs.
3. Layout guard: `.github/scripts/check-rust-layout.sh` exits 0. Every module opens with a `//! # Title` header (examples and tests included); `MaildirFsError` opens src/coroutine.rs, the subdirectory names open src/maildir.rs, and each type of src/flag.rs, src/store.rs and the scripted host is followed by its inherent impl, then its trait impls.

Breaking: `client::MaildirClientError` is now `client::error::MaildirClientError`, `client::MaildirClientStd` is now `client::std::MaildirClientStd`.
