---
cairn: tasks
change: the-app-catalogue
---

# Tasks

- [x] Coroutines and tests on io-free master's paths by concern
- [x] src/client.rs: `MaildirSession`, `MaildirRun` and `MaildirRunAsync` through `run_traits!`; src/client/std.rs deleted; `MaildirClientError` without `Fs` and `Transport`
- [x] Cargo.toml: pimalaya-stream removed, `std` down to gethostname, io-free-hosts as a dev-dependency (`std`, `fs`) patched on its master branch
- [x] tests/scripted/mod.rs `fs` module, tests/on_disk/mod.rs; tests/client.rs on blocking and async catalogues; the on-disk tests on io-free-hosts
- [x] Example and doc examples on `app!`
- [x] Docs: src/lib.rs header, README, CHANGELOG, AGENTS.md, CONTRIBUTING.md, docs/design.md
- [x] Spec folded (client, delivery, flags, listing, entry-lookup, testing), log written
- [x] Gate: fmt, clippy on all targets with warnings denied (all features, none, `client`, `std`, default), tests (all, none, default), doc with warnings denied, layout guard, cairn/verify.sh
