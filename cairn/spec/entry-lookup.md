---
cairn: spec
capability: entry-lookup
status: current
---

# Entry lookup

How a Maildir entry identifier resolves to the file that read and mutation operations act on.

### Requirement: Locate an exact logical ID or complete basename

Lookup SHALL accept an entry's parsed logical ID or its complete basename, never an arbitrary prefix. It SHALL resolve suffixed entries in both `new/` and `cur/`, returning the actual path, source subdirectory and the flags parsed from that path. Lookup and reading SHALL NOT rename an entry or change its bytes or flags.

#### Scenario: Suffixed new entry listed by logical ID

- GIVEN `new/abc,U=5:2,` on Unix, or the platform-equivalent suffix
- WHEN the logical ID `abc,U=5` that listing returns is located
- THEN the selected path is the suffixed new entry and its flags are empty

#### Scenario: Overlapping IDs

- GIVEN `cur/abc:2,S` and `cur/abc123:2,F`
- WHEN `abc` is located
- THEN only the entry with logical ID `abc` is selected
- AND if that entry is absent, lookup returns NotFound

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
