# Design

## I/O-free coroutines

Every Maildir operation is a plain `async fn` over io-free that asks the filesystem requests it needs, one path per request, instead of performing them itself. The caller answers each request through an io-free pump. This keeps the whole Maildir logic in a no_std core usable from a blocking host, an async runtime or an in-memory test harness, with no I/O baked in.

The requests are io-free's shared filesystem group (metadata, directory read, create, remove and sync, file read, write, copy, remove and sync, rename, canonical path). The coroutine module holds the MaildirIo bound naming the ones Maildir asks, so a coroutine runs over io-free's own Fs vocabulary or over any application vocabulary embedding the group, and the MaildirFsError naming the path a request failed on. The wall clock, the process id, a counter and the host name a delivery names its entry after are no requests: they come in a MaildirUnique given to the coroutine before it runs, which the std client draws from the process.

## Concepts as modules

The tree lives under maildir (the cur/new/tmp lifecycle: create, delete, list, load, rename), entries under entry (the delivery protocol and the store/get/read/list/locate/copy/move/delete lifecycle), flags under flag (the info-suffix rewrite plus the new to cur move it implies: add, remove, set) and the dovecot-keywords sidecar under dovecot. Each concept folder keeps its coroutines next to a sibling file holding the shared types they operate on.

## Path split and layout resolution

Two path types keep the logical and the physical apart. MaildirFsPath is the literal, forward-slash filesystem path. MaildirPath is the logical mailbox hierarchy. MaildirStore translates one into the other under its layout: fs (nested real directories, plain Maildir being the zero-subfolder degenerate case) or Maildir++ (the root is itself INBOX and subfolders are flat dot-prefixed siblings). The translation is a pure function, so the same coroutines drive both layouts.

## Keyword strategies

Maildir encodes only the six IANA flag letters in the filename. Custom keywords round-trip through one of two optional strategies, chosen by the MaildirOptions a coroutine is given: the dovecot-keywords sidecar mapping slot letters to keyword strings, or an inline X-Keywords / X-Label header injected into and stripped from the message body.

The coroutines own both ends of that round trip, so a read resolves what a store serialised: the entries they hand back carry their keywords already resolved, against the sidecar of the Maildir they were listed from and the header the options name. A caller reads MaildirFullEntry::flags rather than interpreting a filename itself, which is what keeps the meaning of a Maildir name in one place. The composition itself is pure, in MaildirFlags::with_keywords; the coroutines only load the table.

## Client surfaces

The client module carries the MaildirClient and MaildirClientAsync traits: an implementor writes run (pumping a coroutine against its filesystem), store and unique, and inherits every operation, each one coroutine. The traits need the client feature alone, no std. MaildirClientStd, under the std feature, answers the requests with pimalaya-stream's FsHost, acknowledges the syncs without flushing when skip_sync is set, and adds a threaded batch read.
