---
cairn: spec
capability: testing
status: current
---

# Testing

Where the tests live and the host they run the coroutines on.

### Requirement: Tests through the public API live in tests/

A test going through the public API SHALL live in tests/, grouped by topic into a few test binaries, one submodule per source module; src/ SHALL keep only the unit tests of private items. No item SHALL be made public for a test.

#### Scenario: A coroutine test

- GIVEN a test running a public coroutine on the scripted host
- WHEN the crate is laid out
- THEN the test lives in tests/, in the binary of its area (tests/dovecot.rs, tests/entry.rs, tests/flag.rs, tests/maildir.rs, tests/path.rs, tests/client.rs)

### Requirement: The scripted host

The scripted host of tests/scripted/mod.rs SHALL run a coroutine with no filesystem: `script` and `run` check each request against the next step of a script, compared whole, and answer it with the step's reply, every step left unasked failing the test; `tree` answers from an in-memory tree instead, the next one each time a directory is read again, acknowledging every change; `host` answers each request with a function. Every run SHALL tell the requests asked, in order. `unique` SHALL give the `MaildirUnique` of every name minted in tests: time 1 s 2 ns, pid 3, counter 4, host `host`.

### Requirement: Commands run on test catalogues

The commands SHALL be tested on `app!` and `app_async!` catalogues, never on a client of the tests' own: tests/client.rs over the scripted `fs` module of tests/scripted/mod.rs, answering each request with a function and telling every request; the end-to-end tests over io-free-hosts' `fs::std` in a temporary directory, never a real store, through tests/on_disk/mod.rs (`OnDisk`, the catalogue and the `MaildirSession` of the store). io-free-hosts SHALL be a dev-dependency only, with its `std` and `fs` features.

#### Scenario: A test on disk

- GIVEN a test delivering into a temporary store
- WHEN it builds `OnDisk::new(root)`
- THEN it calls the commands on `disk.app`, lending them `disk.session`
