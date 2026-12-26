---
cairn: log
change: pim-on-endpoints
landed: 2026-12-19
---

# The pim binding on io-pim's endpoints

Driven by io-pim's change endpoints-by-delegation (io-pim cairn/changes/endpoints-by-delegation), which took over the binding shape of the-account-layer (io-pim cairn/changes/the-account-layer): the capability traits implemented on the binding's configuration, the session lent by the caller, params structs in and output structs out, a secret given in clear instead of asked of the host. No change folder here: the change is recorded in io-pim.

- 4a38773: `MaildirPimBackend` is `MaildirPimConfig`, implementing io-pim's `PimBackend` with `type Session = ()`, each capability taking `&self` and the lent `&mut ()`. `PimSessionOpen` opens and closes nothing, the secret ignored (secrecy joined the `pim` feature for its `SecretString`). io-pim became a path patch.
- 5ac61c2, b38b0a4, 0619ae7: the mailbox, message, flag, search and vacation capabilities take their params structs and give their outputs (`PimMailboxCreated`, `PimMailboxRenamed`, `PimMailboxDeleted`, `PimMessageAdded`, `PimFlagged` with the flags' spellings, and so on). A mailbox listing resolves each alias it is given to the path of its Maildir, one failing to resolve left out (tests/pim.rs).
- 8a35ee4: the wall clock and the host's identity as host requests, logged in cairn/log/2026-12-18-host-requests.md; the binding draws no name input, and `pim` builds `no_std`. That commit left the client capability's first requirement saying a coroutine asks no clock and no identity: fixed here.
- 1901407: `PimCapabilities::support` reads the configuration, serving `FlagsImportant` and `FlagsJunk` only with `MaildirOptions::dovecot_keywords` on (test `a_keyword_flag_is_served_with_the_dovecot_keywords_file_only`). The envelope filter, an async closure whose future io-pim's `Send` capability traits could not name `Send`, is a private trait `Keep` with `Every` and `Hits`.
- bb63573: pimalaya-config and io-notify patched in Cargo.toml for io-pim's secret source; no code change.

Capabilities moved: pim is new, with "The contract is implemented on the configuration", "A session opens and closes nothing", "A listing resolves the aliases it is given", "Keyword flags are served with the keyword file only" and "The binding draws no name input". Client: "Every operation is a coroutine over the filesystem group" names the time and env requests. No earlier requirement of the binding existed to remove.
