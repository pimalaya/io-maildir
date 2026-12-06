---
cairn: delta
change: a-failed-delivery-leaves-no-tmp-file
---

# Delta

## ADDED Requirements

Capability: delivery.

### Requirement: A failed delivery leaves no file under tmp/

A store, a copy or a keyword-file write failing after its file under `tmp/` was created SHALL ask the host to remove that file (`FsFileRemove`) before failing: when the write or the copy of the bytes fails, when the flush of the file fails, when the final name is taken, and when the rename fails. The operation SHALL fail with the error of the request that failed, never with the removal's: a removal failing leaves a stray file in `tmp/`, which is no message, and is logged, a file already gone counting as removed. A creation failing created nothing and SHALL remove nothing: a file already at that name is another operation's. A delivery given again the `MaildirUnique` of a failed one then finds no file of it in the way.

An interruption keeps its meaning: a request the host interrupted SHALL end the operation at once, no removal asked, and an interrupted removal SHALL end it interrupted.

#### Scenario: A flush failing

- GIVEN a store whose flush of `tmp/<id>` the host fails with `PermissionDenied`
- WHEN the store runs
- THEN the host is asked to remove `tmp/<id>`, and the store fails with `PermissionDenied` naming it

#### Scenario: A subdirectory that cannot be written

- GIVEN a Maildir whose `cur/` forbids writing, on Unix
- WHEN a message is stored into `cur/`, then an entry copied into it
- THEN both fail with `PermissionDenied`, `tmp/` is empty after each, and the same store succeeds once `cur/` can be written

#### Scenario: A file under tmp/ that cannot be removed

- GIVEN a keyword-file write whose rename over `dovecot-keywords` fails with `PermissionDenied`, and whose file under `tmp/` the host cannot remove
- WHEN the write runs
- THEN it fails with the `PermissionDenied` of the rename

#### Scenario: An interrupted flush

- GIVEN a store whose flush of `tmp/<id>` the host interrupts
- WHEN the store runs
- THEN it fails interrupted, and no removal is asked

## MODIFIED Requirements

Capability: flags.

### Requirement: The keyword file is rewritten whole or not at all

The sentence on how the new content reaches the file gains its failure: a write, a flush or a rename failing SHALL remove the file under `tmp/`, as a failed delivery does, `dovecot-keywords` left as it was.

## REMOVED Requirements
