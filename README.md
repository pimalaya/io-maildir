# I/O Maildir [![Documentation](https://img.shields.io/docsrs/io-maildir?style=flat&logo=docs.rs&logoColor=white)](https://docs.rs/io-maildir/latest/io_maildir) [![Matrix](https://img.shields.io/badge/chat-%23pimalaya-blue?style=flat&logo=matrix&logoColor=white)](https://matrix.to/#/#pimalaya:matrix.org) [![Mastodon](https://img.shields.io/badge/news-%40pimalaya-blue?style=flat&logo=mastodon&logoColor=white)](https://fosstodon.org/@pimalaya) [![Sponsor](https://img.shields.io/badge/sponsor-pink?style=flat&logo=github-sponsors&logoColor=white)](https://pimalaya.org/sponsor/)

Maildir client library for Rust

This library is composed of 2 layers, both no_std:

- Low-level **I/O-free** coroutines: `async fn`s over [io-free](https://github.com/pimalaya/io-free), [io-fs](https://github.com/pimalaya/io-fs), [io-time](https://github.com/pimalaya/io-time) and [io-env](https://github.com/pimalaya/io-env) containing the whole Maildir logic, usable anywhere
- High-level **commands** (`client` feature): `MaildirRun` and `MaildirRunAsync`, io-free's runners extended with every Maildir operation, called on the application's `app!` catalogue; the filesystem, the wall clock, the process id and the host name belong to its modules ([io-fs-std](https://github.com/pimalaya/io-fs-std), [io-time-std](https://github.com/pimalaya/io-time-std) and [io-env-std](https://github.com/pimalaya/io-env-std) are some)

The `std` feature adds the conversions between Maildir paths and std's paths.

## Table of contents

- [Features](#features)
- [Specification coverage](#specification-coverage)
- [Usage](#usage)
- [Examples](#examples)
- [AI policy](https://github.com/pimalaya/.github/blob/master/AI_POLICY.md)
- [License](#license)
- [Social](#social)
- [Contributing](./CONTRIBUTING.md)
- [Sponsoring](#sponsoring)

## Features

- **I/O-free coroutines**: no_std `async fn`s asking io-fs's filesystem requests, one path each; no filesystem calls, no async runtime, run them from any blocking, async or fuzz harness.
- **Maildir delivery**: write to the temporary directory, then atomically rename into place, minting a unique identifier from the current time, process id, a counter and hostname, given to the coroutine by its caller.
- **Mailbox lifecycle**: create, delete, list and rename Maildirs by logical name.
- **Layouts**: the nested layout, plain Maildir being its zero-subfolder case, and the Maildir++ flat-dotted layout with the root as inbox.
- **Flags**: read and rewrite the standard flag letters carried in the entry filename info suffix.
- **Custom keywords**: round-trip keywords with no standard letter through the dovecot-keywords sidecar or an inline header.
- **Commands on any runtime**: blocking or async, the same commands run on the application's catalogue, whatever its filesystem module.

> [!TIP]
> I/O Maildir is written in [Rust](https://www.rust-lang.org/) and uses [cargo features](https://doc.rust-lang.org/cargo/reference/features.html) to gate the optional commands and std layers. The default feature set is declared in [Cargo.toml](./Cargo.toml) or on [docs.rs](https://docs.rs/crate/io-maildir/latest/features).

## Specification coverage

Maildir is a de-facto format rather than an RFC, so this library implements it as I/O-agnostic coroutines. It covers the delivery protocol (write to the temporary directory, then atomically rename into the new or current directory, minting a unique identifier from time, process id and hostname), the mailbox lifecycle (create, delete, list and rename), both the nested and the Maildir++ flat-dotted layouts, the standard flag letters carried in the filename info suffix, and custom keywords resolved through either the dovecot-keywords sidecar or an inline header.

## Usage

An application declares its catalogue once with io-free's `app!`, its filesystem, env and time modules from [io-fs-std](https://github.com/pimalaya/io-fs-std), [io-env-std](https://github.com/pimalaya/io-env-std) and [io-time-std](https://github.com/pimalaya/io-time-std) or its own, then calls the commands of `MaildirRun` on it, lending them the `MaildirSession` of its store:

```rust,ignore
use io_free::app;
use io_maildir::{
    client::{MaildirRun, MaildirSession},
    flag::MaildirFlags,
    maildir::MaildirSubdir,
};

app! {
    env: io_env_std;
    fs: io_fs_std;
    time: io_time_std;
}

let mut app = App::new(&());
let session = MaildirSession::new("/home/me/Mail");

let inbox = app.maildir_load(&session, "INBOX")?;
let flags = MaildirFlags::default();
let stored = app.maildir_entry_store(&session, &inbox, MaildirSubdir::New, &flags, bytes)?;
let entries = app.maildir_entry_list(&inbox)?;
```

An async catalogue (`app_async!`) runs the same commands through `MaildirRunAsync`, each a `Send` future.

See documentation at [docs.rs](https://docs.rs/io-maildir/latest/io_maildir).

## Examples

See complete examples at [./examples](./examples).

## License

This project is licensed under either of:

- [MIT license](LICENSE-MIT)
- [Apache License, Version 2.0](LICENSE-APACHE)

## Social

- Chat on [Matrix](https://matrix.to/#/#pimalaya:matrix.org)
- News on [Mastodon](https://fosstodon.org/@pimalaya) or [RSS](https://fosstodon.org/@pimalaya.rss)
- Mail at [pimalaya.org@posteo.net](mailto:pimalaya.org@posteo.net)

## Sponsoring

[![nlnet](https://nlnet.nl/logo/banner-160x60.png)](https://nlnet.nl/)

Special thanks to the [NLnet foundation](https://nlnet.nl/) and the [European Commission](https://www.ngi.eu/) that have been financially supporting the project for years:

- 2022 → 2023: [NGI Assure](https://nlnet.nl/project/Himalaya/)
- 2023 → 2024: [NGI Zero Entrust](https://nlnet.nl/project/Pimalaya/)
- 2024 → 2026: [NGI Zero Core](https://nlnet.nl/project/Pimalaya-PIM/)
- 2026 → 2027: [NGI Zero Commons Fund](https://nlnet.nl/project/Pimalaya-pimdir/)

This program is part of Pimalaya, free software funded entirely by grants and donations. If you find it useful, consider [sponsoring](https://pimalaya.org/sponsor/) its development:

[![GitHub](https://img.shields.io/badge/-GitHub%20Sponsors-fafbfc?logo=GitHub%20Sponsors)](https://github.com/sponsors/soywod)
[![Ko-fi](https://img.shields.io/badge/-Ko--fi-ff5e5a?logo=Ko-fi&logoColor=ffffff)](https://ko-fi.com/pimalaya)
[![Buy Me a Coffee](https://img.shields.io/badge/-Buy%20Me%20a%20Coffee-ffdd00?logo=Buy%20Me%20A%20Coffee&logoColor=000000)](https://www.buymeacoffee.com/pimalaya)
[![Liberapay](https://img.shields.io/badge/-Liberapay-f6c915?logo=Liberapay&logoColor=222222)](https://liberapay.com/pimalaya)
[![thanks.dev](https://img.shields.io/badge/-thanks.dev-000000?logo=data:image/svg+xml;base64,PHN2ZyB3aWR0aD0iMjQuMDk3IiBoZWlnaHQ9IjE3LjU5NyIgY2xhc3M9InctMzYgbWwtMiBsZzpteC0wIHByaW50Om14LTAgcHJpbnQ6aW52ZXJ0IiB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciPjxwYXRoIGQ9Ik05Ljc4MyAxNy41OTdINy4zOThjLTEuMTY4IDAtMi4wOTItLjI5Ny0yLjc3My0uODktLjY4LS41OTMtMS4wMi0xLjQ2Mi0xLjAyLTIuNjA2di0xLjM0NmMwLTEuMDE4LS4yMjctMS43NS0uNjc4LTIuMTk1LS40NTItLjQ0Ni0xLjIzMi0uNjY5LTIuMzQtLjY2OUgwVjcuNzA1aC41ODdjMS4xMDggMCAxLjg4OC0uMjIyIDIuMzQtLjY2OC40NTEtLjQ0Ni42NzctMS4xNzcuNjc3LTIuMTk1VjMuNDk2YzAtMS4xNDQuMzQtMi4wMTMgMS4wMjEtMi42MDZDNS4zMDUuMjk3IDYuMjMgMCA3LjM5OCAwaDIuMzg1djEuOTg3aC0uOTg1Yy0uMzYxIDAtLjY4OC4wMjctLjk4LjA4MmExLjcxOSAxLjcxOSAwIDAgMC0uNzM2LjMwN2MtLjIwNS4xNTYtLjM1OC4zODQtLjQ2LjY4Mi0uMTAzLjI5OC0uMTU0LjY4Mi0uMTU0IDEuMTUxVjUuMjNjMCAuODY3LS4yNDkgMS41ODYtLjc0NSAyLjE1NS0uNDk3LjU2OS0xLjE1OCAxLjAwNC0xLjk4MyAxLjMwNXYuMjE3Yy44MjUuMyAxLjQ4Ni43MzYgMS45ODMgMS4zMDUuNDk2LjU3Ljc0NSAxLjI4Ny43NDUgMi4xNTR2MS4wMjFjMCAuNDcuMDUxLjg1NC4xNTMgMS4xNTIuMTAzLjI5OC4yNTYuNTI1LjQ2MS42ODIuMTkzLjE1Ny40MzcuMjYuNzMyLjMxMi4yOTUuMDUuNjIzLjA3Ni45ODQuMDc2aC45ODVabTE0LjMxNC03LjcwNmgtLjU4OGMtMS4xMDggMC0xLjg4OC4yMjMtMi4zNC42NjktLjQ1LjQ0NS0uNjc3IDEuMTc3LS42NzcgMi4xOTVWMTQuMWMwIDEuMTQ0LS4zNCAyLjAxMy0xLjAyIDIuNjA2LS42OC41OTMtMS42MDUuODktMi43NzQuODloLTIuMzg0di0xLjk4OGguOTg0Yy4zNjIgMCAuNjg4LS4wMjcuOTgtLjA4LjI5Mi0uMDU1LjUzOC0uMTU3LjczNy0uMzA4LjIwNC0uMTU3LjM1OC0uMzg0LjQ2LS42ODIuMTAzLS4yOTguMTU0LS42ODIuMTU0LTEuMTUydi0xLjAyYzAtLjg2OC4yNDgtMS41ODYuNzQ1LTIuMTU1LjQ5Ny0uNTcgMS4xNTgtMS4wMDQgMS45ODMtMS4zMDV2LS4yMTdjLS44MjUtLjMwMS0xLjQ4Ni0uNzM2LTEuOTgzLTEuMzA1LS40OTctLjU3LS43NDUtMS4yODgtLjc0NS0yLjE1NXYtMS4wMmMwLS40Ny0uMDUxLS44NTQtLjE1NC0xLjE1Mi0uMTAyLS4yOTgtLjI1Ni0uNTI2LS40Ni0uNjgyYTEuNzE5IDEuNzE5IDAgMCAwLS43MzctLjMwNyA1LjM5NSA1LjM5NSAwIDAgMC0uOTgtLjA4MmgtLjk4NFYwaDIuMzg0YzEuMTY5IDAgMi4wOTMuMjk3IDIuNzc0Ljg5LjY4LjU5MyAxLjAyIDEuNDYyIDEuMDIgMi42MDZ2MS4zNDZjMCAxLjAxOC4yMjYgMS43NS42NzggMi4xOTUuNDUxLjQ0NiAxLjIzMS42NjggMi4zNC42NjhoLjU4N3oiIGZpbGw9IiNmZmYiLz48L3N2Zz4=)](https://thanks.dev/u/gh/soywod)
[![PayPal](https://img.shields.io/badge/-PayPal-0079c1?logo=PayPal&logoColor=ffffff)](https://www.paypal.com/paypalme/soywod)
