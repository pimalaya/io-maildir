//! # Hand driver
//!
//! The one hand driver of the crate's tests: each resumes a coroutine
//! from the test and answers each request in process, with no catalogue
//! and no host. [`script`] and [`run`] answer from a script: each
//! request it asks must be the next step, compared whole, and gets the
//! step's reply. [`tree`] answers from an in-memory tree instead, the
//! next one each time a directory is read again, acknowledging every
//! change: for tests about what a coroutine finds rather than the order
//! it asks.
//!
//! The inputs of a unique name are no step: every driver answers the
//! wall clock 1 s 2 ns, the process id 3 and the host name `host`, so a
//! name minted reads `1.#<counter>M2P3.host`. The counter comes from a
//! count every test of the process shares, so each request reads it as
//! 4 ([`minted`]), and a test reading an id the coroutine returned reads
//! it through [`minted`] too. Every run tells where each input was asked
//! among the filesystem requests ([`Run::inputs`]).

#![allow(dead_code)]

use core::{future::Future, pin::pin, time::Duration};

use alloc::{
    collections::BTreeSet,
    string::{String, ToString},
    vec::Vec,
};

use io_env::{EnvHostnameGet, EnvPidGet};
use io_free::{
    buffer::ReadBufferNone,
    pump::{Pump, PumpState},
    vocab,
    vocab::Yields,
};
use io_fs::{
    FsError, FsOutput, FsYield,
    dir::{FsDirEntry, FsDirRemoveParams},
    file::{FsFileWriteMode, FsFileWriteParams},
    path::{FsKind, FsMeta, FsPath, FsPathPair},
};
use io_time::TimeWall;

vocab! {
    Hand, HandYield, HandOutput {
        Fs(group io_fs::fs_group),
        Wall(TimeWall),
        Pid(EnvPidGet),
        Hostname(EnvHostnameGet),
    }
}

/// The wall clock every driver answers.
pub const WALL: Duration = Duration::new(1, 2);

/// The process id every driver answers.
pub const PID: u32 = 3;

/// The host name every driver answers.
pub const HOSTNAME: &str = "host";

/// `text` with the counter of each name minted from the answers of the
/// drivers read as 4: `1.#<counter>M2P3.host` reads `1.#4M2P3.host`.
pub fn minted(text: &str) -> String {
    const HEAD: &str = "1.#";
    const TAIL: &str = "M2P3.host";

    let mut out = String::new();
    let mut rest = text;

    while let Some(at) = rest.find(HEAD) {
        let (head, after) = rest.split_at(at + HEAD.len());
        let digits = after.bytes().take_while(u8::is_ascii_hexdigit).count();
        out.push_str(head);

        if digits > 0 && after[digits..].starts_with(TAIL) {
            out.push('4');
            rest = &after[digits..];
        } else {
            rest = after;
        }
    }

    out.push_str(rest);
    out
}

/// One filesystem request, as the coroutine asked it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Ask {
    /// [`FsPathMeta`](io_fs::path::FsPathMeta) of this path.
    Meta(String),
    /// [`FsPathRename`](io_fs::path::FsPathRename) from, to.
    Rename(String, String),
    /// [`FsPathCanonicalize`](io_fs::path::FsPathCanonicalize) of this
    /// path.
    Canonicalize(String),
    /// [`FsDirRead`](io_fs::dir::FsDirRead) of this path.
    DirRead(String),
    /// [`FsDirCreate`](io_fs::dir::FsDirCreate) of this path.
    DirCreate(String),
    /// Recursive [`FsDirRemove`](io_fs::dir::FsDirRemove) of this path.
    DirRemove(String),
    /// [`FsDirSync`](io_fs::dir::FsDirSync) of this path.
    DirSync(String),
    /// [`FsFileRead`](io_fs::file::FsFileRead) of this path.
    FileRead(String),
    /// [`FsFileWrite`](io_fs::file::FsFileWrite) creating this path new
    /// and empty ([`FsFileWriteMode::CreateNew`]).
    FileCreate(String),
    /// [`FsFileWrite`](io_fs::file::FsFileWrite) of these bytes as the
    /// whole file at this path ([`FsFileWriteMode::Create`]).
    FileWrite(String, Vec<u8>),
    /// [`FsFileRemove`](io_fs::file::FsFileRemove) of this path.
    FileRemove(String),
    /// [`FsFileCopy`](io_fs::file::FsFileCopy) from, to.
    FileCopy(String, String),
    /// [`FsFileSync`](io_fs::file::FsFileSync) of this path.
    FileSync(String),
}

impl Ask {
    /// The step asking this request and answered `reply`.
    pub fn then(self, reply: Reply) -> Step {
        Step { ask: self, reply }
    }

    /// The step asking this request and answered done.
    pub fn done(self) -> Step {
        self.then(Reply::Done)
    }

    /// The step asking this request and failed with `err`.
    pub fn fail(self, err: FsError) -> Step {
        self.then(Reply::Fail(err))
    }
}

/// The requests, by name.
impl Ask {
    /// [`Ask::Meta`] of `path`.
    pub fn meta(path: &str) -> Ask {
        Ask::Meta(path.into())
    }

    /// [`Ask::Rename`] of `from` to `to`.
    pub fn rename(from: &str, to: &str) -> Ask {
        Ask::Rename(from.into(), to.into())
    }

    /// [`Ask::DirRead`] of `path`.
    pub fn dir_read(path: &str) -> Ask {
        Ask::DirRead(path.into())
    }

    /// [`Ask::DirCreate`] of `path`.
    pub fn dir_create(path: &str) -> Ask {
        Ask::DirCreate(path.into())
    }

    /// [`Ask::DirRemove`] of `path`.
    pub fn dir_remove(path: &str) -> Ask {
        Ask::DirRemove(path.into())
    }

    /// [`Ask::DirSync`] of `path`.
    pub fn dir_sync(path: &str) -> Ask {
        Ask::DirSync(path.into())
    }

    /// [`Ask::FileRead`] of `path`.
    pub fn file_read(path: &str) -> Ask {
        Ask::FileRead(path.into())
    }

    /// [`Ask::FileCreate`] of `path`.
    pub fn file_create(path: &str) -> Ask {
        Ask::FileCreate(path.into())
    }

    /// [`Ask::FileWrite`] of `bytes` at `path`.
    pub fn file_write(path: &str, bytes: &[u8]) -> Ask {
        Ask::FileWrite(path.into(), bytes.into())
    }

    /// [`Ask::FileRemove`] of `path`.
    pub fn file_remove(path: &str) -> Ask {
        Ask::FileRemove(path.into())
    }

    /// [`Ask::FileCopy`] of `from` to `to`.
    pub fn file_copy(from: &str, to: &str) -> Ask {
        Ask::FileCopy(from.into(), to.into())
    }

    /// [`Ask::FileSync`] of `path`.
    pub fn file_sync(path: &str) -> Ask {
        Ask::FileSync(path.into())
    }
}

/// How the host answers a request.
#[derive(Clone, Debug)]
pub enum Reply {
    /// A change done, a copy of no byte.
    Done,
    /// What a path is.
    Kind(FsKind),
    /// A directory's entries.
    Entries(Vec<FsDirEntry>),
    /// A file's bytes.
    Bytes(Vec<u8>),
    /// A canonical path.
    Path(String),
    /// A failure.
    Fail(FsError),
}

/// One request the coroutine must ask, and its reply.
#[derive(Clone, Debug)]
pub struct Step {
    /// The request.
    pub ask: Ask,
    /// The reply.
    pub reply: Reply,
}

/// What a scripted run gave.
#[derive(Debug)]
pub struct Run<T> {
    /// The output of the coroutine.
    pub output: T,
    /// Every request, in order.
    pub asks: Vec<Ask>,
    /// Every input of a unique name asked, with the count of requests
    /// asked before it.
    pub inputs: Vec<(usize, Input)>,
}

/// An input of a unique name, as the coroutine asked it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    /// [`TimeWall`].
    Wall,
    /// [`EnvPidGet`].
    Pid,
    /// [`EnvHostnameGet`].
    Hostname,
}

/// The reply giving the entries of a directory, each name with its kind.
pub fn entries(names: &[(&str, FsKind)]) -> Reply {
    let entry = |(name, kind): &(&str, FsKind)| FsDirEntry {
        name: name.to_string(),
        kind: *kind,
        link: false,
    };

    Reply::Entries(names.iter().map(entry).collect())
}

/// Runs `coroutine` against `steps`, then checks every step was asked.
pub fn script<F: Future>(coroutine: F, steps: &[Step]) -> F::Output {
    run(coroutine, steps).output
}

/// Runs `coroutine` against `steps`, then checks every step was asked,
/// telling every request.
pub fn run<F: Future>(coroutine: F, steps: &[Step]) -> Run<F::Output> {
    let mut steps = steps.iter();

    let run = host(coroutine, |ask| match steps.next() {
        Some(step) if step.ask == *ask => step.reply.clone(),
        Some(step) => panic!("expected {:?}, got {ask:?}", step.ask),
        None => panic!("unexpected {ask:?}"),
    });

    let left: Vec<_> = steps.map(|step| &step.ask).collect();
    assert!(left.is_empty(), "never asked: {left:?}");
    run
}

/// Runs `coroutine` against an in-memory tree, telling every request.
///
/// Each tree lists files and directories by path with their kind; a
/// directory holding a listed path is there too. A directory read the
/// second time since the tree was taken moves to the next tree, the last
/// one staying. A path no tree lists is missing, but a directory read
/// lists nothing; a file reads empty, a canonical path is the path
/// itself, and every change is acknowledged without changing the tree.
pub fn tree<F: Future>(coroutine: F, trees: &[&[(&str, FsKind)]]) -> Run<F::Output> {
    let mut index = 0;
    let mut read = BTreeSet::new();

    host(coroutine, |ask| {
        let tree = trees[index.min(trees.len() - 1)];

        match ask {
            Ask::Meta(path) => match tree_kind(tree, path) {
                Some(kind) => Reply::Kind(kind),
                None => Reply::Fail(FsError::NotFound),
            },
            Ask::DirRead(path) => {
                if !read.insert(path.clone()) {
                    index += 1;
                    read.clear();
                    read.insert(path.clone());
                }

                let tree = trees[index.min(trees.len() - 1)];
                Reply::Entries(tree_entries(tree, path))
            }
            Ask::FileRead(_) => Reply::Bytes(Vec::new()),
            Ask::Canonicalize(path) => Reply::Path(path.clone()),
            _ => Reply::Done,
        }
    })
}

/// Runs `coroutine` against one in-memory tree of files, each with its
/// bytes, telling every request.
///
/// A path ending with `/` is an empty directory, a directory holding a
/// listed path is there too, a path nothing lists is missing, a canonical
/// path is the path itself, and every change is acknowledged without
/// changing the files.
pub fn disk<F: Future>(coroutine: F, files: &[(&str, &[u8])]) -> Run<F::Output> {
    disk_denying(coroutine, files, None)
}

/// Runs `coroutine` as [`disk`] does, the reading of `denied`, a file or a
/// directory, and what a directory holds refused by the host.
pub fn disk_denying<F: Future>(
    coroutine: F,
    files: &[(&str, &[u8])],
    denied: Option<&str>,
) -> Run<F::Output> {
    let tree = Vec::from_iter(files.iter().map(|(path, _)| (*path, FsKind::File)));
    let inside = |path: &str| {
        let rest = denied.and_then(|denied| path.strip_prefix(denied));
        rest.is_some_and(|rest| rest.starts_with('/'))
    };

    host(coroutine, |ask| match ask {
        Ask::Meta(path) if inside(path) => Reply::Fail(FsError::PermissionDenied),
        Ask::DirRead(path) | Ask::FileRead(path)
            if inside(path) || denied == Some(path.as_str()) =>
        {
            Reply::Fail(FsError::PermissionDenied)
        }
        Ask::Meta(path) => match tree_kind(&tree, path) {
            Some(kind) => Reply::Kind(kind),
            None => Reply::Fail(FsError::NotFound),
        },
        Ask::DirRead(path) => match tree_kind(&tree, path) {
            Some(FsKind::Dir) => {
                let mut entries = tree_entries(&tree, path);
                entries.retain(|entry| !entry.name.is_empty());
                Reply::Entries(entries)
            }
            _ => Reply::Fail(FsError::NotFound),
        },
        Ask::FileRead(path) => match files.iter().find(|(listed, _)| listed == path) {
            Some((_, bytes)) => Reply::Bytes(bytes.to_vec()),
            None => Reply::Fail(FsError::NotFound),
        },
        Ask::Canonicalize(path) => Reply::Path(path.clone()),
        _ => Reply::Done,
    })
}

/// What `path` is in `tree`.
fn tree_kind(tree: &[(&str, FsKind)], path: &str) -> Option<FsKind> {
    if let Some((_, kind)) = tree.iter().find(|(listed, _)| *listed == path) {
        return Some(*kind);
    }

    let inside = |(listed, _): &&(&str, FsKind)| {
        let rest = listed.strip_prefix(path);
        rest.is_some_and(|rest| rest.starts_with('/'))
    };

    tree.iter().find(inside).map(|_| FsKind::Dir)
}

/// The entries of the directory `path` in `tree`.
fn tree_entries(tree: &[(&str, FsKind)], path: &str) -> Vec<FsDirEntry> {
    let mut entries: Vec<FsDirEntry> = Vec::new();

    for (listed, kind) in tree {
        let Some(rest) = listed.strip_prefix(path) else {
            continue;
        };
        let Some(rest) = rest.strip_prefix('/') else {
            continue;
        };

        let (name, kind) = match rest.split_once('/') {
            Some((name, _)) => (name, FsKind::Dir),
            None => (rest, *kind),
        };

        if entries.iter().all(|entry| entry.name != name) {
            let name = name.into();
            entries.push(FsDirEntry {
                name,
                kind,
                link: false,
            });
        }
    }

    entries
}

/// Runs `coroutine`, answering each filesystem request with `answer`,
/// telling every one, the inputs of a unique name answered as the module
/// says.
pub fn host<F: Future>(coroutine: F, mut answer: impl FnMut(&Ask) -> Reply) -> Run<F::Output> {
    let coroutine = pin!(coroutine);
    let mut buffer = ReadBufferNone::default();
    let mut pump = Pump::<Hand, _, _>::new(coroutine, &mut buffer);
    let mut asks = Vec::new();
    let mut inputs = Vec::new();

    let output = loop {
        let (request, reply_to) = match pump.resume() {
            PumpState::Complete(output) => break output,
            PumpState::Yielded { request, answer } => (request, answer),
        };

        let request = match request {
            HandYield::Fs(request) => request,
            HandYield::Wall(()) => {
                inputs.push((asks.len(), Input::Wall));
                reply_to.reply(<Hand as Yields<TimeWall>>::reply(WALL));
                continue;
            }
            HandYield::Pid(()) => {
                inputs.push((asks.len(), Input::Pid));
                reply_to.reply(<Hand as Yields<EnvPidGet>>::reply(PID));
                continue;
            }
            HandYield::Hostname(()) => {
                inputs.push((asks.len(), Input::Hostname));
                let hostname = HOSTNAME.to_string();
                reply_to.reply(<Hand as Yields<EnvHostnameGet>>::reply(hostname));
                continue;
            }
        };

        let ask = ask_of(request);
        let reply = answer(&ask);
        asks.push(ask);
        reply_to.reply(HandOutput::Fs(output_of(&asks[asks.len() - 1], reply)));
    };

    Run {
        output,
        asks,
        inputs,
    }
}

/// The [`Ask`] of a request, each minted name read through [`minted`].
fn ask_of(request: FsYield) -> Ask {
    let m = |path: String| minted(&path);

    match request {
        FsYield::PathMeta(path) => Ask::Meta(m(text(&path))),
        FsYield::PathRename(FsPathPair { from, to }) => Ask::Rename(m(from), m(to)),
        FsYield::PathCanonicalize(path) => Ask::Canonicalize(m(path)),
        FsYield::DirRead(path) => Ask::DirRead(m(path)),
        FsYield::DirCreate(path) => Ask::DirCreate(m(path)),
        FsYield::DirRemove(FsDirRemoveParams { path, recursive }) => {
            assert!(recursive, "a Maildir removes a directory whole");
            Ask::DirRemove(m(path))
        }
        FsYield::DirSync(path) => Ask::DirSync(m(path)),
        FsYield::FileRead(path) => Ask::FileRead(m(text(&path))),
        FsYield::FileWrite(FsFileWriteParams {
            path,
            bytes,
            mode,
            private,
        }) => {
            assert!(!private, "{path}");
            match mode {
                FsFileWriteMode::CreateNew => {
                    assert!(bytes.is_empty(), "{path}: a file is created empty");
                    Ask::FileCreate(m(path))
                }
                FsFileWriteMode::Create => Ask::FileWrite(m(path), bytes),
                mode => panic!("{path}: a Maildir write is no {mode:?}"),
            }
        }
        FsYield::FileRemove(path) => Ask::FileRemove(m(path)),
        FsYield::FileCopy(FsPathPair { from, to }) => Ask::FileCopy(m(from), m(to)),
        FsYield::FileSync(path) => Ask::FileSync(m(path)),
        _ => panic!("a Maildir coroutine asks no ranged or truncating request"),
    }
}

/// The text of a path a coroutine asked, built from text.
fn text(path: &FsPath) -> String {
    path.to_str().expect("a Maildir path is valid UTF-8").into()
}

/// The host's output answering `ask` with `reply`.
fn output_of(ask: &Ask, reply: Reply) -> FsOutput<'static> {
    let meta = |kind| FsMeta {
        kind,
        len: 0,
        modified: None,
        inode: 0,
    };

    match (ask, reply) {
        (Ask::Meta(_), Reply::Kind(kind)) => FsOutput::PathMeta(Ok(meta(kind))),
        (Ask::Meta(_), Reply::Fail(err)) => FsOutput::PathMeta(Err(err)),
        (Ask::Rename(..), reply) => FsOutput::PathRename(unit(reply)),
        (Ask::Canonicalize(_), Reply::Path(path)) => FsOutput::PathCanonicalize(Ok(path)),
        (Ask::Canonicalize(_), Reply::Fail(err)) => FsOutput::PathCanonicalize(Err(err)),
        (Ask::DirRead(_), Reply::Entries(entries)) => FsOutput::DirRead(Ok(entries)),
        (Ask::DirRead(_), Reply::Fail(err)) => FsOutput::DirRead(Err(err)),
        (Ask::DirCreate(_), reply) => FsOutput::DirCreate(unit(reply)),
        (Ask::DirRemove(_), reply) => FsOutput::DirRemove(unit(reply)),
        (Ask::DirSync(_), reply) => FsOutput::DirSync(unit(reply)),
        (Ask::FileRead(_), Reply::Bytes(bytes)) => FsOutput::FileRead(Ok(bytes)),
        (Ask::FileRead(_), Reply::Fail(err)) => FsOutput::FileRead(Err(err)),
        (Ask::FileCreate(_) | Ask::FileWrite(..), reply) => FsOutput::FileWrite(unit(reply)),
        (Ask::FileRemove(_), reply) => FsOutput::FileRemove(unit(reply)),
        (Ask::FileCopy(..), Reply::Done) => FsOutput::FileCopy(Ok(0)),
        (Ask::FileCopy(..), Reply::Fail(err)) => FsOutput::FileCopy(Err(err)),
        (Ask::FileSync(_), reply) => FsOutput::FileSync(unit(reply)),
        (ask, reply) => panic!("no reply {reply:?} to {ask:?}"),
    }
}

/// The reply of a request answering nothing but done or failed.
fn unit(reply: Reply) -> Result<(), FsError> {
    match reply {
        Reply::Done => Ok(()),
        Reply::Fail(err) => Err(err),
        reply => panic!("expected done or a failure, got {reply:?}"),
    }
}
