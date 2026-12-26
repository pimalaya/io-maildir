---
cairn: spec
capability: delivery
status: current
---

# Entry delivery

How an entry enters a Maildir: the unique name it is given, and the steps a reader may observe while it gets there.

### Requirement: A unique name minted per delivery

Every entry entering a Maildir SHALL be given a name minted from the wall clock, the process id, a counter and the hostname, written `{secs}.#{counter:x}M{nanos}P{pid}.{hostname}`, so the same inputs give the same bytes. The coroutine SHALL ask the wall clock (io-time's `TimeWall`), the process id (io-env's `EnvPidGet`) and the host name (`EnvHostnameGet`) of its host when it names the file, in that order, never before it runs, so a value read at the start of a long operation never names a file written at its end; no command takes them. The counter SHALL be drawn between the process id and the host name from one process-wide atomic count (`core::sync::atomic`) shared by every coroutine of the crate, which is what keeps two names of one clock tick apart. A host whose clock reads before the Unix epoch answers the epoch, and one whose name is not valid UTF-8 an empty name (io-env-std answers `gethostname().into_string().unwrap_or_default()`). A character of the hostname the name cannot hold (`/`, NUL and the info separator) SHALL be written in octal after a backslash (`\057`, `\000`, `\072` for the colon), so a hostname adds neither a path segment nor an info section to the name; in a store whose separator is not the colon, where the backslash is reserved too, it SHALL be written `_`, as `\` and `:` are. An entry delivered from another Maildir SHALL NOT reuse the source basename: a name carries folder-specific metadata baked into it by other tools, such as mbsync's `,U=<uid>` infix, which is valid only in the folder that wrote it and would corrupt the destination's sync state or silently overwrite a same-named entry there. A copy SHALL return the id it minted, so the caller can name the delivered entry. A store allocating keyword slots SHALL write the `dovecot-keywords` file through a temporary file of its own name, asked when that file is made, renamed away before the entry is named and written.

Each file SHALL be named from inputs asked for it alone: a caller gives none, so no two operations of a process share a counter. A store, a copy, a move and a keyword-file write SHALL replace no entry and no temporary file: the file under `tmp/` SHALL first be created empty with `FsFileWriteMode::CreateNew`, a file there failing the operation with `AlreadyExists` naming it, then filled (a store and a keyword-file write write their bytes into it with `FsFileWriteMode::Create`, handed to the host without a copy, a write failing removing the file; a copy copies the bytes over it), and before the rename into `new/` or `cur/` (a move's rename included) the final name SHALL be probed with `FsPathMeta`, a name taken failing the operation with `AlreadyExists` naming it, the operation's own file under `tmp/` removed and a moved entry left where it was. io-fs's filesystem group has no rename refusing to replace, so the probe narrows the race with another process taking the name between the probe and the rename; it does not close it. The rename of a keyword file's temporary file over `dovecot-keywords` replaces that file on purpose.

#### Scenario: A copy of an mbsync entry

- GIVEN a source entry whose name carries a `,U=<uid>` infix
- WHEN it is copied into another Maildir
- THEN the delivered entry carries a freshly minted name with no `,U=` infix, and the source flags

#### Scenario: A hostname holding a slash and a colon

- GIVEN the hostname `mail/host:25`
- WHEN an entry is delivered
- THEN its name ends `.mail\057host\07225`

#### Scenario: The name made of the answers

- GIVEN inputs of time `1` s and `2` ns, pid `3`, counter `4` and hostname `host`
- WHEN a name is minted from them, twice
- THEN both read `1.#4M2P3.host`

#### Scenario: The inputs asked when the file is named

- GIVEN a store into `cur/` of an entry carrying a keyword new to the `dovecot-keywords` file
- WHEN it runs
- THEN it asks `TimeWall`, `EnvPidGet` and `EnvHostnameGet` once the keyword file is found missing, just before creating the keyword file's temporary file, and again once that file is renamed and its folder flushed, just before creating the entry's

#### Scenario: A name taken in new/

- GIVEN a host answering the wall clock `1` s `2` ns, the process id `3` and the host name `host`, the counter drawn `4`, and `new/1.#4M2P3.host` taken
- WHEN an entry is stored into `new/`
- THEN the store fails with `AlreadyExists` naming `new/1.#4M2P3.host`, which keeps its bytes, `tmp/` left empty

#### Scenario: A copy or a move onto a name taken

- GIVEN an entry `cur/1.#4M2P3.host:2,S` in the target, at the name the copy or the move draws
- WHEN a seen entry of another Maildir is copied, then moved, into it
- THEN both fail with `AlreadyExists` naming that entry, which keeps its bytes, and the source entry stays in place

### Requirement: Delivery is staged in tmp/

Every entry entering a Maildir, whether written from a caller's bytes or copied from another entry, SHALL be written under `tmp/` and renamed into `cur/` or `new/`. A reader enumerating the destination SHALL never observe the entry under its final name until every byte of it is there, so a process that dies mid-delivery leaves at worst a stray file in `tmp/`, which is not a message.

#### Scenario: A stored message

- GIVEN a message stored into `cur/`
- WHEN the store completes
- THEN the bytes were written under `tmp/` and renamed into `cur/`, leaving `tmp/` empty

#### Scenario: A copied message

- GIVEN an entry copied into another Maildir
- WHEN the copy completes
- THEN the bytes were copied under the target's `tmp/` and renamed into the target's `cur/`, leaving `tmp/` empty

#### Scenario: A copy interrupted mid-flight

- GIVEN a copy whose process dies between the first byte and the last
- WHEN the destination Maildir is enumerated
- THEN no entry under a final name is holding a truncated message

### Requirement: A delivery reported done is flushed to stable storage

A store or a copy SHALL ask the host to flush the entry under `tmp/` (`FsFileSync`) before the rename, and to flush the directory it was renamed into (`FsDirSync`) after it. A move, being a rename alone, SHALL ask for the source and the target directories to be flushed after it. A delivery reported done then survives a power cut, where staging in `tmp/` alone covers a dying process. The application's filesystem module SHALL answer both requests; io-fs-std's `FsHostStd` syncs the file or directory, and where the platform cannot flush a directory, or a read-only file, acknowledges the request as it is. Flag writes and folder operations ask for no flush. A `tmp/` gone since the Maildir was loaded (an empty-directory pruner, a sync or backup tool, a Maildir kept in git) SHALL be created again: a store, a copy or a keyword-file write whose creation of its empty file under `tmp/` fails with `NotFound` SHALL ask `FsDirCreate` for `tmp/` once and the creation once more, a second failure naming the temporary file; the creation carries no byte, so asking it again costs no copy of a message, and the peak memory of a store stays bounded by the message size. The normal case asks no directory creation: a store is six requests, the creation, the write, its flush, the probe of the final name, the rename and the flush of the subdirectory; a copy is the same with `FsFileCopy` in place of the write.

Flushing is the default and costs two flushes per delivery, which a bulk import or a first synchronisation of tens of thousands of messages pays in full. An application MAY name in its catalogue a filesystem module acknowledging both requests without flushing, the coroutines still asking them: deliveries then run at the speed of the page cache and stay safe against a dying process, and a power cut may lose or truncate the entries delivered shortly before it. Such a module suits an application that can deliver again what was lost, and no other; the library ships no switch for it.

#### Scenario: A stored message

- GIVEN a message stored into `new/`
- WHEN the store runs
- THEN the host is asked, in order, to create `tmp/<id>` new and empty, write the message into it, flush it, read the metadata of `new/<id>` (answered `NotFound`), rename `tmp/<id>` to `new/<id>` and flush `new/`

#### Scenario: A bulk import on a module skipping the flushes

- GIVEN a catalogue whose filesystem module acknowledges the flush requests without flushing
- WHEN a message is stored
- THEN the same six requests are made and the two flushes are acknowledged without touching the disk

#### Scenario: A Maildir whose tmp/ was pruned

- GIVEN a Maildir whose `tmp/` was removed after it was loaded
- WHEN a message is stored, an entry copied into it, and a message stored with a new keyword
- THEN each creation of `tmp/<id>` failing with `NotFound` is followed by the creation of `tmp/` and of `tmp/<id>` again, and the three are delivered

### Requirement: A failed delivery leaves no file under tmp/

A store, a copy or a keyword-file write failing after its file under `tmp/` was created SHALL ask the host to remove that file (`FsFileRemove`) before failing: when the write or the copy of the bytes fails, when the flush of the file fails, when the final name is taken, and when the rename fails. The operation SHALL fail with the error of the request that failed, never with the removal's: a removal failing leaves a stray file in `tmp/`, which is no message, and is logged, a file already gone counting as removed. A creation failing created nothing and SHALL remove nothing: a file already at that name is another operation's. A later delivery drawing the name of a failed one then finds no file of it in the way.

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

### Requirement: A move is a single rename

Moving an entry into another Maildir SHALL be one rename from the source path to the freshly minted destination name, so the entry exists at exactly one of the two paths at any instant.

### Requirement: The source of a copy is untouched

Copying SHALL leave the source entry byte for byte as it was, under its own name in its own Maildir, whatever happens to the destination.

### Requirement: A copy and a move return the id they minted

`maildir_entry_copy` and `maildir_entry_move`, coroutines and commands alike, SHALL complete with the id minted for the delivered entry, so a caller reports the entry by the name it has afterwards.

### Requirement: The store root is never deleted nor renamed

`maildir_delete` and `maildir_rename` SHALL refuse a name that resolves to the store root or outside it (empty, `.`, `..` or holding either as a segment), before any request, with `NotAFolder`. In Maildir++ `.` would resolve to the parent of the root.

#### Scenario: Deleting `.`

- GIVEN a store whose root is a Maildir holding `Work` and a Maildir++ `.Sent`
- WHEN `.` is deleted
- THEN the delete is refused and nothing is removed

### Requirement: A name resolving onto a Maildir subdirectory is refused

In the fs layout a folder sits beside the `cur`, `new` and `tmp` of its parent, so a name holding one of the three as a segment resolves onto the parent's own messages. `maildir_create`, `maildir_delete`, `maildir_rename` and `maildir_load` SHALL refuse such a name with `NotAFolder` before any request, as they SHALL refuse a `.` or `..` segment in either layout. Maildir++ SHALL accept the three names, which resolve to `.cur`, `.new` and `.tmp`. `maildir_create` and `maildir_load` SHALL accept a name with no segment, the store root, which delete and rename refuse. Names are compared as written.

#### Scenario: A folder named `new` in the fs layout

- GIVEN an fs-layout store whose root is a Maildir holding an unread message
- WHEN `new` is created, loaded, deleted or renamed, or a folder is renamed to it
- THEN each call is refused and `new/` holds the message alone

#### Scenario: A folder named `new` in Maildir++

- GIVEN a Maildir++ store
- WHEN `new` is created
- THEN `.new` is a Maildir and the root's `new/` is untouched

### Requirement: A Maildir++ folder is renamed and deleted with its children

On Maildir++, `maildir_rename` SHALL read the root, then rename every root entry named `.<from>.*` along with `.<from>`, as the fs layout moves the subtree, and SHALL refuse with `TargetExists`, before any rename, when one of the new names already exists. `maildir_delete` SHALL remove every `.<name>.*` entry along with `.<name>`.

#### Scenario: Renaming a Maildir++ folder holding a child

- GIVEN a Maildir++ store holding `.Lists.rust`, `.Lists.rust.Kaffee` and `.Lists.rustacean`
- WHEN `Lists/rust` is renamed `Lists/go`
- THEN the store holds `.Lists.go`, `.Lists.go.Kaffee` and `.Lists.rustacean`
