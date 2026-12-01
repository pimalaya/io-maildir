---
cairn: log
change: keywords-refused-on-an-unreadable-table
landed: 2026-12-01
---

# Keywords refused on an unreadable table

`MaildirClient::copy` and `r#move` read the keywords of an entry through the source's `dovecot-keywords` file with the loader made for reads, which answers an empty table when the file cannot be read. No letter of the entry then named a keyword, all were dropped, and the entry landed without them, the transfer succeeding. Reproduced with the committed Himalaya on a scratch store: `:2,Scd` moved as `:2,S`, exit 0.

`entry_keywords` now loads the source's file with the failing loader, so the transfer is refused before the entry is touched. An entry carrying no keyword letter is transferred without the file being read, a missing file still names no letter, and a read still degrades to unresolved keywords. cairn/spec/flags.md gains the requirement; tests/keyword_file.rs has the test, which fails on the earlier code.

Found while the unified commands were said again as coroutines (branch `io-pim`), a trial set aside the same day.
