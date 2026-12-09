---
cairn: spec
capability: listing
status: current
---

# Maildir listing

How the Maildirs of a store are found.

### Requirement: Plain files in a store do not stop the listing

Listing SHALL descend only into children that are directories (a symlink to one included), so the plain files a store holds beside its folders, such as dovecot's `dovecot-uidlist`, `dovecot-keywords` and `subscriptions`, are skipped rather than read as directories.

#### Scenario: A folder holding a dovecot-uidlist file

- GIVEN an fs-layout store whose Maildir `Archive` holds a `dovecot-uidlist` file and a nested Maildir `Archive/2026`
- WHEN the store is listed
- THEN `Archive` and `Archive/2026` are returned and no error is raised

### Requirement: One unreadable folder does not stop the listing

`maildir_list` SHALL list the rest of the store past a folder or a folder link it cannot read, and SHALL return each in its `MaildirListing::unreadable` as a `MaildirUnreadableFolder { path, error }`, probing the `cur`, `new` and `tmp` of a folder it cannot read one by one. A folder gone when read and a link to a folder the walk already reached SHALL be no failure. `maildir_entry_read_readable` SHALL likewise read the rest past an entry it cannot read, and SHALL return each in its `MaildirEntriesRead::unreadable` as a `MaildirUnreadableEntry { entry, error }`, in the order the entries were given, where `maildir_entry_read_many` fails naming the entry's path. Only an interruption SHALL end either. Every filesystem failure a coroutine reports SHALL name the path it failed on.

#### Scenario: An unreadable message among three

- GIVEN a Maildir holding three messages, the file of one unreadable to the user
- WHEN `maildir_entry_read_readable` reads the three
- THEN its `entries` hold the two others, and its `unreadable` holds the third's entry and the permission error naming its path

### Requirement: A symlink back into the walk is not followed twice

The listing SHALL skip a symlink whose target is a folder the walk already reached (an ancestor included), with a warning, so a link back to the root or to an ancestor lists no folder twice.

#### Scenario: A link to the root

- GIVEN an fs-layout store holding `Work` and a symlink `Loop` to the root
- WHEN the store is listed
- THEN only `Work` is returned

### Requirement: Loading a folder that cannot be searched names the error

`maildir_load` SHALL report a `cur`, `new` or `tmp` subdirectory it cannot read the metadata of for another reason than its absence (a permission error) as that error naming the path, not as a missing subdirectory.

A subdirectory replaced by a file after the load SHALL read as an empty one: io-free-hosts' `FsHostStd` answers the `ENOTDIR` of reading it as `NotFound`, so a listing or a lookup finds nothing there and fails no more than for a missing subdirectory.
