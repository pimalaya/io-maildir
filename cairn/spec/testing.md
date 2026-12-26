---
cairn: spec
capability: testing
status: current
---

# Testing

Where the tests live and what they run the coroutines on.

### Requirement: Tests through the public API live in tests/

A crate tests on two levels (GUIDELINES tests-002). A pure function SHALL be unit tested in the `#[cfg(test)] mod tests` closing its file in src/, touching no filesystem. A test driving a public coroutine by hand SHALL live in tests/, in the binary of its area (tests/dovecot.rs, tests/entry.rs, tests/flag.rs, tests/maildir.rs), on the crate's one hand driver. Integration tests SHALL live in tests/ (see "Integration tests run on a real store"). No item SHALL be made public for a test, and src/ SHALL hold no test code outside its test modules.

#### Scenario: A coroutine test

- GIVEN a test running a public coroutine on the hand driver
- WHEN the crate is laid out
- THEN the test lives in tests/, in the binary of its area

#### Scenario: A pure function test

- GIVEN a test of a path, a flag parser, a header edit, the dovecot-keywords table or a minted name
- WHEN the crate is laid out
- THEN the test lives in the test module of the function's own file in src/

### Requirement: The hand driver

The hand driver of tests/scripted/mod.rs SHALL resume a coroutine from the test and answer each request in process, with no catalogue, no host and no filesystem: `script` and `run` check each request against the next step of a script, compared whole, and answer it with the step's reply, every step left unasked failing the test; `tree` answers from an in-memory tree instead, the next one each time a directory is read again, acknowledging every change; `host` answers each request with a function. Every run SHALL tell the requests asked, in order. The inputs of a unique name SHALL be no step: every driver answers the wall clock 1 s 2 ns, the process id 3 and the host name `host`, and every run SHALL tell where each input was asked among the filesystem requests (`Run::inputs`). The counter is drawn from a count every test of the process shares, so each request SHALL read the counter of a name minted from those answers as 4 (`minted`), and a test reading a path or an id the coroutine returned SHALL read it through `minted` too.

### Requirement: Integration tests run on a real store

The integration tests SHALL run production code through the public commands against the operating system: io-fs-std's module in a temporary directory, through tests/on_disk/mod.rs (`OnDisk`, the catalogue and the `MaildirSession` of the store), never a real mail store. A test is integration when its outcome rests on what the filesystem does (an error kind the OS gives, a symlink, a mode bit, a round trip through several commands, a Maildir++ tree renamed for real); a decision the coroutine takes alone on ordinary answers is a hand-driven test, not an on-disk one. No catalogue SHALL hold a module of the tests' own standing in for the filesystem host. tests/skip_sync.rs (`FsUnsynced`, io-fs-std's module with the flushes acknowledged unflushed) is the one such module left, waiting on the owner's ruling (change two-level-tests, question 4). The catalogues SHALL name io-env-std's and io-time-std's modules for the inputs of a unique name, but tests/tmp_clash.rs, whose env and time modules answer a fixed clock, process id and host so the name a delivery draws is known; the filesystem there is io-fs-std's, and the file holds that one test alone, the counter being shared by the process. io-fs-std, io-env-std and io-time-std SHALL be dev-dependencies only.

#### Scenario: A test on disk

- GIVEN a test delivering into a temporary store
- WHEN it builds `OnDisk::new(root)`
- THEN it calls the commands on `disk.app`, lending them `disk.session`

#### Scenario: A Maildir++ store on disk

- GIVEN a temporary store in the Maildir++ layout
- WHEN it creates `Lists` and `Lists/rust`, stores into the second, copies to the inbox, renames `Lists` to `Archive` and deletes it
- THEN `.Lists` and `.Lists.rust` hold their cur/new/tmp, the entry follows its folder into `.Archive.rust`, and only the inbox is left

#### Scenario: A tmp file already there

- GIVEN a catalogue answering a fixed clock, process id and host, the counter learnt from a first delivery, and a file at the tmp name the next delivery draws
- WHEN that delivery runs
- THEN it fails with `AlreadyExists` naming the tmp path, and the file is left as it was
