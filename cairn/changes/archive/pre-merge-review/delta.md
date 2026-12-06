---
cairn: delta
change: pre-merge-review
---

# Delta

## ADDED Requirements

Capability: flags.

### Requirement: A flag write replaces no other entry

A flag write whose rename changes the entry's path SHALL first probe the new name, and SHALL fail with `AlreadyExists` naming it when anything is there, both files left as they were: two files under one unique name, which only another program can make, never cost one of them. A rename keeping the path asks no probe. As for a delivery, the probe narrows but does not close the race with another process taking the name between the probe and the rename.

#### Scenario: Two files under one unique name

- GIVEN `new/abc` holding A and `cur/abc:2,S` holding B, on Unix
- WHEN `S` is added to `abc`
- THEN the write fails with `AlreadyExists` naming `cur/abc:2,S`, which still holds B, and `new/abc` still holds A

Capability: client.

### Requirement: An error says its own level

Every error SHALL be written by hand, with its own `Display` and `Error`, and no derive crate. A message SHALL describe its own level only, the error it wraps returned by `source()` and printed nowhere else: `MaildirFsError` SHALL read `Maildir filesystem request on <path> failed`, its `FsError` as source, whose own source is the host's error when it gave one. An error wrapping another one whole SHALL forward that error's message and source. The variants of `MaildirClientError` SHALL be named after the coroutine error they hold, Target_Verb without the crate prefix (`DovecotLoad`, `EntryGet`, `MaildirLoad`).

#### Scenario: A folder that cannot be searched

- GIVEN a folder `Locked` whose mode forbids searching it
- WHEN it is loaded
- THEN the error reads `Maildir filesystem request on <root>/Locked/cur failed`, its source the permission error, and no message of the chain repeats another

## MODIFIED Requirements

## REMOVED Requirements
