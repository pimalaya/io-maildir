---
cairn: spec
capability: pim
status: current
---

# The pim binding

How the `pim` feature serves io-pim's contract: a Maildir store as a backend, keeping no session.

### Requirement: The contract is implemented on the configuration

`MaildirPimConfig`, holding the `MaildirStore` and the `MaildirOptions`, SHALL implement io-pim's `PimBackend` with `type Session = ()`, and every capability trait of io-pim on it, each method taking `&self`, an `Io<V>`, the `&mut ()` its caller lends and the capability's params struct (`PimEnvelopeListParams`, `PimMailboxCreateParams`, `PimMessageAddParams`, `PimFlagWriteParams`, and so on), and giving the capability's output struct (`PimEnvelopes`, `PimMailboxCreated`, `PimMessageAdded`, `PimFlagged`, and so on). The binding SHALL keep no state between calls, each call reading the store anew. The capability traits implemented SHALL be io-pim's `Send` variants: every future the binding gives SHALL be `Send`. A capability a Maildir does not serve (submit, vacation) keeps the contract's default, answered `Unsupported`.

#### Scenario: A listing then a search

- GIVEN a configuration over a store holding a Maildir `Work`
- WHEN the caller lists the envelopes of `Work`, then searches it
- THEN both read the store through the filesystem requests alone, the search evaluated in the coroutine with io-pimdir's `pim_search_hit` on each message and its flags

### Requirement: A session opens and closes nothing

`PimSessionOpen::session_open` SHALL ask nothing of the host and ignore any secret given, and `session_close` SHALL ask nothing. The binding SHALL ask the host no secret.

#### Scenario: An open with a secret

- GIVEN a configuration and a secret
- WHEN a session opens, then closes
- THEN no request is asked

### Requirement: A listing resolves the aliases it is given

A mailbox listing SHALL resolve each alias of `PimMailboxListParams::aliases` as a mailbox argument to the path of its Maildir, and give the pairs in `PimMailboxes::aliases`; an alias failing to resolve SHALL be left out, the listing succeeding.

#### Scenario: An alias with no Maildir

- GIVEN a store holding `Sent` and no `Junk`
- WHEN the mailboxes are listed with the aliases `Sent` and `Junk`
- THEN the output resolves `Sent` to the path of its Maildir and names no `Junk`

### Requirement: An unreadable item keeps its reason

An envelope listing or search SHALL give each message file it cannot read, and a mailbox listing each folder, in `errors`, coded `message-unreadable` or `mailbox-unreadable`, the whole chain of the failure in `sources`, the filesystem's reason last.

#### Scenario: A message file without read permission

- GIVEN a Maildir holding a message the user may not read
- WHEN its envelopes are listed
- THEN the others are listed, and the `sources` of the error hold `Maildir filesystem request on <path> failed`, then `Permission denied on path`

### Requirement: Keyword flags are served with the keyword file only

`PimCapabilities::support` SHALL read the configuration: the important and junk flags (`FlagsImportant`, `FlagsJunk`), kept as custom keywords, SHALL be served (partial) only with `MaildirOptions::dovecot_keywords` on, and declared unsupported otherwise; every other capability SHALL be answered by the declared rows. A flag write SHALL give each flag spelled as it was given (`PimFlagged::spellings`).

#### Scenario: Keywords off

- GIVEN a configuration whose `dovecot_keywords` is off
- WHEN the caller asks the support of `FlagsImportant`
- THEN it is declared, not served

#### Scenario: Keywords on

- GIVEN a configuration whose `dovecot_keywords` is on
- WHEN the caller asks the support of `FlagsJunk`
- THEN it is served, partial

### Requirement: The binding draws no name input

The binding SHALL give no wall clock, process id nor host name to the coroutines it runs: a delivery asks them of the catalogue when it names a file (see the delivery capability), so the `pim` feature SHALL build `no_std`.

#### Scenario: A message added

- GIVEN a catalogue answering the filesystem, time and env requests
- WHEN the caller adds a message to a Maildir
- THEN the coroutine asks `TimeWall`, `EnvPidGet` and `EnvHostnameGet` when it names the entry, and the output names its id
