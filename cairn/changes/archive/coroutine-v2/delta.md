---
cairn: delta
change: coroutine-v2
---

# Delta

## ADDED Requirements

Capability: client (a new cairn/spec/client.md).

### Requirement: Every operation is a coroutine over the filesystem group

Every Maildir operation SHALL be an `async fn` over io-free, bounded by `MaildirIo`, asking the requests of io-free's filesystem group, one path per request, and nothing else: no clock, no randomness, no identity, no lock. A failed request SHALL end the coroutine with a `MaildirFsError` naming the path it asked, its `err` the group's `FsError`, unless the coroutine gives that failure a meaning of its own, which its documentation states. A request answered `FsError::Interrupted` SHALL end the coroutine at once, whatever meaning it gives other failures.

#### Scenario: A read interrupted in a batch

- GIVEN three entries to read, the host interrupting the first read
- WHEN `maildir_entry_read_readable` reads them
- THEN it fails with the interruption and asks no other read

### Requirement: The client traits carry every operation

`MaildirClient` and `MaildirClientAsync` SHALL carry every operation as a default method running one coroutine over io-free's `Fs` vocabulary through `run`, with the store `store` gives and the options `options` gives (none by default), drawing the inputs of a unique name through `unique` only for the operations that may write a file of their own. Both traits and `MaildirClientError` SHALL build with the `client` feature alone, without `std`. `MaildirClientStd`, under `std`, SHALL answer every request with pimalaya-stream's `FsHost` and draw the inputs with `MaildirUnique::draw`.

#### Scenario: A client of its own

- GIVEN a client implementing `run`, `store` and `unique` over a host of its own
- WHEN it creates a Maildir, then stores an entry
- THEN the creation draws no unique name and the store draws one, naming the entry after it

## MODIFIED Requirements

Capability: delivery.

### Requirement: A unique name minted per delivery

Every entry entering a Maildir SHALL be given a name minted from the current time, the process id, a counter and the hostname, given to the coroutine before it runs as a `MaildirUnique`: the core keeps no state and asks none of them, so the same inputs give the same name. A caller SHALL give each delivery a counter it gave to no other in the process, which is what keeps two deliveries of one clock tick apart; `MaildirUnique::draw` SHALL read the system clock, the process id, a process-wide counter and the host name. A character of the hostname the name cannot hold (`/`, NUL and the info separator) SHALL be written in octal after a backslash (`\057`, `\000`, `\072` for the colon), so a hostname adds neither a path segment nor an info section to the name; in a store whose separator is not the colon, where the backslash is reserved too, it SHALL be written `_`, as `\` and `:` are. An entry delivered from another Maildir SHALL NOT reuse the source basename: a name carries folder-specific metadata baked into it by other tools, such as mbsync's `,U=<uid>` infix, which is valid only in the folder that wrote it and would corrupt the destination's sync state or silently overwrite a same-named entry there. A copy SHALL return the id it minted, so the caller can name the delivered entry. A store allocating keyword slots SHALL write the `dovecot-keywords` file through a temporary file named after the same inputs, renamed away before the entry is written.

Each operation SHALL be given inputs of its own: `MaildirUnique` has no default, and `MaildirClient::unique` draws fresh ones per call. A store, a copy, a move and a keyword-file write SHALL replace no entry and no temporary file: the file under `tmp/` SHALL first be created empty with `FsFileWriteMode::CreateNew`, a file there failing the operation with `AlreadyExists` naming it, then filled (a store and a keyword-file write write their bytes into it with `FsFileWriteMode::Create`, handed to the host without a copy, a write failing removing the file; a copy copies the bytes over it), and before the rename into `new/` or `cur/` (a move's rename included) the final name SHALL be probed with `FsPathMeta`, a name taken failing the operation with `AlreadyExists` naming it, the operation's own file under `tmp/` removed and a moved entry left where it was. io-free's filesystem group has no rename refusing to replace, so the probe narrows the race with another process taking the name between the probe and the rename; it does not close it. The rename of a keyword file's temporary file over `dovecot-keywords` replaces that file on purpose.

#### Scenario: A copy of an mbsync entry

- GIVEN a source entry whose name carries a `,U=<uid>` infix
- WHEN it is copied into another Maildir
- THEN the delivered entry carries a freshly minted name with no `,U=` infix, and the source flags

#### Scenario: A hostname holding a slash and a colon

- GIVEN the hostname `mail/host:25`
- WHEN an entry is delivered
- THEN its name ends `.mail\057host\07225`

#### Scenario: The same inputs twice

- GIVEN a `MaildirUnique` of time `1` s and `2` ns, pid `3`, counter `4` and hostname `host`
- WHEN two entries are stored into `new/` with it
- THEN the first is named `1.#4M2P3.host`, and the second fails with `AlreadyExists` naming `new/1.#4M2P3.host`, which still holds the first, `tmp/` left empty

#### Scenario: A copy or a move onto a name taken

- GIVEN an entry `cur/1.#4M2P3.host:2,S` in the target, stored with the inputs the copy or the move is given
- WHEN a seen entry of another Maildir is copied, then moved, into it
- THEN both fail with `AlreadyExists` naming that entry, which keeps its bytes, and the source entry stays in place

### Requirement: A delivery reported done is flushed to stable storage

A store or a copy SHALL ask the host to flush the entry under `tmp/` (`FsFileSync`) before the rename, and to flush the directory it was renamed into (`FsDirSync`) after it. A move, being a rename alone, SHALL ask for the source and the target directories to be flushed after it. A delivery reported done then survives a power cut, where staging in `tmp/` alone covers a dying process. `MaildirClientStd` SHALL answer both requests with a sync of the file or directory; where the platform cannot flush a directory, or a read-only file, the request SHALL be acknowledged as it is. Flag writes and folder operations ask for no flush. A `tmp/` gone since the Maildir was loaded (an empty-directory pruner, a sync or backup tool, a Maildir kept in git) SHALL be created again: a store, a copy or a keyword-file write whose creation of its empty file under `tmp/` fails with `NotFound` SHALL ask `FsDirCreate` for `tmp/` once and the creation once more, a second failure naming the temporary file; the creation carries no byte, so asking it again costs no copy of a message, and the peak memory of a store stays bounded by the message size. The normal case asks no directory creation: a store is six requests, the creation, the write, its flush, the probe of the final name, the rename and the flush of the subdirectory; a copy is the same with `FsFileCopy` in place of the write.

Flushing is the default and costs two flushes per delivery, which a bulk import or a first synchronisation of tens of thousands of messages pays in full. With `MaildirClientStd::skip_sync` set, the client SHALL acknowledge both requests without flushing, the coroutines still asking them: deliveries then run at the speed of the page cache and stay safe against a dying process, and a power cut may lose or truncate the entries delivered shortly before it. The option suits a caller that can deliver again what was lost, and no other.

#### Scenario: A stored message

- GIVEN a message stored into `new/`
- WHEN the store runs
- THEN the host is asked, in order, to create `tmp/<id>` new and empty, write the message into it, flush it, read the metadata of `new/<id>` (answered `NotFound`), rename `tmp/<id>` to `new/<id>` and flush `new/`

#### Scenario: A bulk import with skip_sync

- GIVEN a client whose `skip_sync` is set
- WHEN a message is stored
- THEN the same six requests are made and the two flushes are acknowledged without touching the disk

#### Scenario: A Maildir whose tmp/ was pruned

- GIVEN a Maildir whose `tmp/` was removed after it was loaded
- WHEN a message is stored, an entry copied into it, and a message stored with a new keyword
- THEN each creation of `tmp/<id>` failing with `NotFound` is followed by the creation of `tmp/` and of `tmp/<id>` again, and the three are delivered

### Requirement: A copy and a move return the id they minted

`maildir_entry_copy`, `maildir_entry_move`, `MaildirClient::entry_copy` and `MaildirClient::entry_move` SHALL complete with the id minted for the delivered entry, so a caller reports the entry by the name it has afterwards.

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

Capability: entry-lookup.

### Requirement: Lookup priority and candidate eligibility

Lookup SHALL first accept an exact file in `new/`, then an exact file in `tmp/`, then an exact file in `cur/`, each probed with one request in that order, stopping at the first regular file, so a complete basename costs no directory read. On a miss it SHALL read `new/`, then `cur/`, choosing the lexicographically first regular file within each, which also settles duplicate logical IDs. It SHALL NOT scan `tmp/`, and SHALL skip dotfiles and non-files.

Empty, dot-prefixed, NUL-containing or path-separated input SHALL return NotFound before any request: `/` in every store, `\` and the drive or stream colon too in a store whose info separator is not the colon, `\` staying a valid basename character on the colon.

#### Scenario: A complete basename in cur/

- GIVEN `cur/abc:2,S`
- WHEN `abc:2,S` is located, then `abc`
- THEN the first costs the three probes and no directory read, the second the three probes then a read of `new/` and one of `cur/`

### Requirement: A directory read carries the kind of each entry

The answer to `FsDirRead` gives, for each entry, whether it is a regular file, a directory or anything else, a symbolic link counting as what it points to, and whether it is a link. Listing and lookup SHALL keep regular files on that answer alone, with no request per entry afterwards: a listing is one read of each subdirectory whatever the size of the Maildir. A symbolic link to nothing (`Missing`, its `link` set) SHALL be no entry, and no entry gone.

#### Scenario: Listing a Maildir

- GIVEN a Maildir holding entries in `new/` and `cur/`, a directory and a dotfile in `cur/`
- WHEN it is listed
- THEN the regular files of `new/` and `cur/` are returned from one read of each

### Requirement: A name gone while read is looked for again

A host that reads the kind of an entry after its name reports an entry gone in between as `Missing`, its `link` unset. Another program renaming an entry to change its flags does exactly that, so the entry exists under a name the read did not see. A listing SHALL then read the subdirectories again, up to three times in all, and SHALL fail with `Unstable` when the last still holds such a name, rather than return a listing short of an entry that exists. A lookup whose only matches are gone SHALL read again likewise, and return NotFound after the last read.

#### Scenario: An entry flagged by another program during the listing

- GIVEN a read reporting `cur/abc:2,` as gone, and the next one listing `cur/abc:2,S`
- WHEN the Maildir is listed
- THEN the listing holds `cur/abc:2,S`, from two reads of each subdirectory

### Requirement: Many identifiers resolve from one read

`maildir_entry_locate_many` and `MaildirClient::entry_locate_many` SHALL resolve any number of identifiers from one read of each of `new/`, `tmp/` and `cur/`, each to the entry the single lookup selects, `tmp/` matching by complete basename only. An identifier naming no entry SHALL be left out of the result.

#### Scenario: Four identifiers

- GIVEN a Maildir and four identifiers, one of them naming no entry
- WHEN they are located together
- THEN three entries are returned from three requests, one per subdirectory

Capability: flags.

### Requirement: The info separator belongs to the store

The character opening the info section SHALL be the `separator` of the `MaildirStore`, the colon unless set otherwise, and every `Maildir` and `MaildirEntry` coming from a store SHALL carry it. Names SHALL be written and split with that character alone, whatever the platform the crate was built for: the core holds no target-specific code, so it builds for any target, and a store kept with `;` or `!` on a filesystem reserving the colon is read the same everywhere. A handle built by hand (`Maildir::from_path`, `MaildirEntry::from_path`) SHALL take the colon. `MaildirClientStd::new` SHALL set `;` on Windows and the colon elsewhere.

A store whose separator is not the colon sits on a filesystem that reserves the colon and takes the backslash as a path separator. In such a store an entry id holding `\` or `:` SHALL be refused as NotFound before any request, and a folder name holding `\` SHALL be refused with `NotAFolder`.

#### Scenario: A store kept with a semicolon

- GIVEN a store whose separator is `;`
- WHEN a seen message is stored, listed, flagged and copied
- THEN it is named `<id>;2,S` then `<id>;2,FS`, listed under `<id>` with its flags, and its copy is named `<copy>;2,FS`

#### Scenario: A foreign separator

- GIVEN `cur/1.host;2,S` in a store whose separator is the colon
- WHEN it is listed
- THEN its id is `1.host;2,S` and it carries no flag

### Requirement: A copy or move keeps the keywords, not the letters

With `MaildirOptions::dovecot_keywords` set, a copy or a move landing in `cur/` of another Maildir SHALL deliver the entry under the keyword letters of the target's own `dovecot-keywords` file, slots allocated there as a store does before the delivery, so every keyword keeps its meaning and no reader sees the source's letters in the target. A letter the source file does not name SHALL be dropped. Without the option, the letters SHALL be carried verbatim.

#### Scenario: Two Maildirs numbering their keywords apart

- GIVEN a source naming `a` `$Important` and `c` `Project X`, a target naming `a` `$Junk`, and an entry `:2,FSac` in the source
- WHEN it is copied to the target
- THEN the copy reads `\Flagged \Seen $Important Project X` and the target file still names `a` `$Junk`

### Requirement: A transfer needs the source's keyword file

With `MaildirOptions::dovecot_keywords` set, a copy or a move of an entry carrying keyword letters SHALL fail, the entry untouched and nothing delivered, when the source's `dovecot-keywords` file cannot be read. An entry carrying no keyword letter SHALL be transferred without reading it, and a source holding no such file names no letter. An entry whose letters the source file names none of SHALL be transferred without reading the target's file, its letters dropped.

#### Scenario: A source file that cannot be read

- GIVEN a source whose `dovecot-keywords` file cannot be read and an entry `:2,Sa` in it
- WHEN it is copied or moved to another Maildir
- THEN the transfer fails, the entry keeps its name and the target holds nothing new

#### Scenario: Letters the source file does not name, a target file that cannot be read

- GIVEN a source naming `a` `Work`, an entry `:2,Sz` in it, and a target whose `dovecot-keywords` file cannot be read
- WHEN it is copied, then moved, to the target
- THEN both land in the target's `cur/` as `<id>:2,S`, the target file untouched

### Requirement: The keyword file is rewritten whole or not at all

`maildir_dovecot_store` SHALL read the `dovecot-keywords` file before writing it, and replace only its slots `a` to `z` (indices 0 to 25) by the given table, keeping in place every line naming a higher index. A file that is not UTF-8, or holds a non-blank line that is not `<index> <name>`, SHALL be refused (`Malformed`) and left as it is, nothing written: the slots such a line stands for are unknown, so no letter is safe to hand out. Reading stays lenient and skips such a line. The new content SHALL be written under the Maildir's `tmp/` with a name minted from the `MaildirUnique` of the call, flushed, and renamed over the file, so a reader sees the old file or the new one. A copy or a move SHALL allocate the target's slots before the delivery, so a refused file fails it before anything lands.

#### Scenario: A file holding indices beyond the letters

- GIVEN a `dovecot-keywords` file reading `0 $Junk`, `26 Beyond`, `30 Far`
- WHEN a message is stored with the new keyword `Work`
- THEN the file reads `0 $Junk`, `26 Beyond`, `30 Far`, `1 Work`

#### Scenario: A file holding a stray line

- GIVEN a `dovecot-keywords` file reading `0 $Junk` then `not a slot`, and an entry `:2,a`
- WHEN the entry is read, then a message is stored with the new keyword `Work`
- THEN the entry reads `$Junk`, the store is refused, and neither the file nor the Maildir changed

Capability: listing.

### Requirement: One unreadable folder does not stop the listing

`maildir_list` SHALL list the rest of the store past a folder or a folder link it cannot read, and SHALL return each in its `MaildirListing::unreadable` as a `MaildirUnreadableFolder { path, error }`, probing the `cur`, `new` and `tmp` of a folder it cannot read one by one. A folder gone when read and a link to a folder the walk already reached SHALL be no failure. `maildir_entry_read_readable` SHALL likewise read the rest past an entry it cannot read, and SHALL return each in its `MaildirEntriesRead::unreadable` as a `MaildirUnreadableEntry { entry, error }`, in the order the entries were given, where `maildir_entry_read_many` fails naming the entry's path. Only an interruption SHALL end either. Every filesystem failure a coroutine reports SHALL name the path it failed on.

#### Scenario: An unreadable message among three

- GIVEN a Maildir holding three messages, the file of one unreadable to the user
- WHEN `maildir_entry_read_readable` reads the three
- THEN its `entries` hold the two others, and its `unreadable` holds the third's entry and the permission error naming its path

### Requirement: Loading a folder that cannot be searched names the error

`maildir_load` SHALL report a `cur`, `new` or `tmp` subdirectory it cannot read the metadata of for another reason than its absence (a permission error) as that error naming the path, not as a missing subdirectory.

A subdirectory replaced by a file after the load SHALL read as an empty one: pimalaya-stream answers the `ENOTDIR` of reading it as `NotFound`, so a listing or a lookup finds nothing there and fails no more than for a missing subdirectory, where 0.5.0's client failed.

## REMOVED Requirements
