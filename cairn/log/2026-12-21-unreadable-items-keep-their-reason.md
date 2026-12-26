---
cairn: log
change: unreadable-items-keep-their-reason
landed: 2026-12-21
---

# Unreadable items keep their reason

The `pim` binding dropped the cause of an unreadable message or folder: its `sources` stopped at `Maildir filesystem request on <path> failed`. They now end on the filesystem's reason (`Permission denied on path`), as Himalaya v3.0.0 told it. The feature is unreleased, so the changelog says nothing of it. Capability moved: pim.
