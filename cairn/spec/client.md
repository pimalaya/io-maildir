---
cairn: spec
capability: client
status: current
---

# Coroutines and clients

How a Maildir operation runs: a coroutine over io-free's filesystem group, and the client traits that drive it.

### Requirement: Every operation is a coroutine over the filesystem group

Every Maildir operation SHALL be an `async fn` over io-free, bounded by `MaildirIo`, asking the requests of io-free's filesystem group, one path per request, and nothing else: no clock, no randomness, no identity, no lock. A failed request SHALL end the coroutine with a `MaildirFsError` naming the path it asked, its `err` the group's `FsError`, unless the coroutine gives that failure a meaning of its own, which its documentation states. A request answered `FsError::Interrupted` SHALL end the coroutine at once, whatever meaning it gives other failures.

#### Scenario: A read interrupted in a batch

- GIVEN three entries to read, the host interrupting the first read
- WHEN `maildir_entry_read_readable` reads them
- THEN it fails with the interruption and asks no other read

### Requirement: The client traits carry every operation

`MaildirClient` and `MaildirClientAsync` SHALL carry every operation as a default method running one coroutine over io-free's `Fs` vocabulary through `run`, with the store `store` gives and the options `options` gives (none by default), drawing the inputs of a unique name through `unique` only for the operations that may write a file of their own. Both traits and `MaildirClientError` SHALL build with the `client` feature alone, without `std`. `MaildirClientStd`, under `std`, SHALL answer every request with pimalaya-stream's `FsHost` and draw the inputs with `MaildirUnique::draw`. The traits SHALL live in `client`, their error in `client::error` and the blocking client in `client::std`, with no re-export.

#### Scenario: A client of its own

- GIVEN a client implementing `run`, `store` and `unique` over a host of its own
- WHEN it creates a Maildir, then stores an entry
- THEN the creation draws no unique name and the store draws one, naming the entry after it

### Requirement: An error says its own level

Every error SHALL be written by hand, with its own `Display` and `Error`, and no derive crate. A message SHALL describe its own level only, the error it wraps returned by `source()` and printed nowhere else: `MaildirFsError` SHALL read `Maildir filesystem request on <path> failed`, its `FsError` as source, whose own source is the host's error when it gave one. An error wrapping another one whole SHALL forward that error's message and source. The variants of `MaildirClientError` SHALL be named after the coroutine error they hold, Target_Verb without the crate prefix (`DovecotLoad`, `EntryGet`, `MaildirLoad`).

#### Scenario: A folder that cannot be searched

- GIVEN a folder `Locked` whose mode forbids searching it
- WHEN it is loaded
- THEN the error reads `Maildir filesystem request on <root>/Locked/cur failed`, its source the permission error, and no message of the chain repeats another
