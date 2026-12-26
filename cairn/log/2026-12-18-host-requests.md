---
cairn: log
change: host-requests
landed: 2026-12-18
---

# Host requests

The owner's ruling of 2026-12-18 (io-free cairn/changes/family-migration/proposal.md, "P3 revised"): the wall clock and the host's identity are requests, asked where the value is used. No change folder: the ruling is recorded in io-free.

- Delivery capability: a unique name is no longer given to the coroutine as a `MaildirUnique`; the coroutine naming a file asks io-time's `TimeWall`, io-env's `EnvPidGet` and `EnvHostnameGet` (in that order) just before it makes the file, and draws the counter, between the pid and the host name, from a process-wide `core::sync::atomic::AtomicU32` of the crate's own. The name stays `{secs}.#{counter:x}M{nanos}P{pid}.{hostname}`, byte for byte the same for the same inputs (`mint_id` untouched). The keyword file's temporary file and the entry stored after it now get a name each, asked in turn, where they shared one.
- Client capability: `MaildirIo` holds `TimeWall`, `EnvPidGet` and `EnvHostnameGet` beside the filesystem requests; a catalogue running the commands names a time and an env module (io-time-std's and io-env-std's).
- Removed from the public API: `entry::MaildirUnique` (now crate-private) and `MaildirUnique::draw`; the `unique` argument of `maildir_entry_store`, `maildir_entry_copy`, `maildir_entry_move`, `maildir_flags_add`, `maildir_flags_set` and `maildir_dovecot_store`, and of their `MaildirRun` and `MaildirRunAsync` commands. The pim binding draws nothing.
- Features: `pim` no longer enables `std`, so `--no-default-features --features pim` builds `no_std`; `std` keeps the conversions between `MaildirFsPath` and std's paths alone. gethostname left the dependencies; io-time and io-env joined them, io-env-std and io-time-std the dev-dependencies, all four path-patched.
- Tests: the hand driver runs over a vocabulary of its own (`Hand`: io-fs's group, `TimeWall`, `EnvPidGet`, `EnvHostnameGet`), answers the inputs itself (1 s 2 ns, pid 3, `host`), tells where they were asked (`Run::inputs`) and reads the counter of a minted name as 4 (`minted`), the counter being shared by the tests of a process. `two_draws_never_share_a_counter` now draws the counter alone. `a_keyword_file_and_its_entry_share_a_name_in_turn` is `a_keyword_file_and_its_entry_are_named_in_turn` and checks where the inputs are asked. delivery_guards.rs `a_tmp_file_already_there_fails_the_delivery_naming_it` moved to tests/tmp_clash.rs, alone in its binary, over env and time modules answering fixed values and the counter learnt from a first delivery. The on-disk catalogues name io-env-std and io-time-std.
- Testing capability: the hand driver and integration requirements say so.
- Downstream left: Himalaya's maildir backend (src/maildir/flag/{add,set}.rs, src/maildir/message/{add,copy,move}.rs) still passes `MaildirUnique::draw()`.
