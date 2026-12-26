//! # The filesystem side of the coroutine core
//!
//! The core itself (vocabularies, driver, pump) lives in [io-free](io_free),
//! the filesystem requests in [io-fs](io_fs). Every coroutine of this crate
//! is an `async fn` bounded by [`MaildirIo`], the requests of io-fs's
//! filesystem group it asks, one path per request, and the three a
//! delivery names its entry after, so it runs over any vocabulary
//! holding them: an application's catalogue holding a filesystem, a time
//! and an env module.
//!
//! Outside the filesystem, Maildir asks only the inputs of a unique name,
//! when it names the file: the host's wall clock ([`TimeWall`]), its
//! process id ([`EnvPidGet`]) and its name ([`EnvHostnameGet`]). The
//! counter telling apart two names of one clock tick is a process-wide
//! count of the crate's own.
//!
//! A failed request ends the coroutine with a [`MaildirFsError`] naming
//! the path, unless the coroutine gives the failure a meaning of its own
//! (a missing subdirectory listing nothing, a missing keyword file naming
//! no keyword). [`FsError::Interrupted`] always ends it at once.

use core::{error::Error, fmt};

use alloc::vec::Vec;

use io_env::{EnvHostnameGet, EnvPidGet};
use io_free::{io::Io, vocab::Yields};
use io_fs::{
    FsAsk, FsError,
    dir::{FsDirCreate, FsDirEntry, FsDirRead, FsDirRemove, FsDirSync},
    file::{
        FsFileCopy, FsFileRead, FsFileRemove, FsFileSync, FsFileWrite, FsFileWriteMode,
        FsFileWriteParams,
    },
    path::{FsKind, FsPathCanonicalize, FsPathMeta, FsPathRename},
};
use io_time::TimeWall;
use log::warn;

use crate::path::MaildirFsPath;

/// A filesystem request failed on a path.
///
/// Its source is [`Self::err`], whose own source is the host's error when
/// it gave one.
#[derive(Clone, Debug)]
pub struct MaildirFsError {
    /// The path the request named, its first one for a rename or a copy.
    pub path: MaildirFsPath,
    /// Why the request failed.
    pub err: FsError,
}

impl MaildirFsError {
    /// Builds the error of a request on `path`.
    pub fn new(path: impl Into<MaildirFsPath>, err: FsError) -> Self {
        let path = path.into();
        Self { path, err }
    }

    /// Whether the host interrupted the request: the coroutine stopped at
    /// once and left its work where it was.
    pub fn is_interrupted(&self) -> bool {
        matches!(self.err, FsError::Interrupted)
    }
}

impl fmt::Display for MaildirFsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Maildir filesystem request on {} failed", self.path)
    }
}

impl Error for MaildirFsError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.err)
    }
}

/// What every Maildir coroutine asks: io-fs's filesystem requests but
/// the ranged reads and writes and the truncation, and the host's wall
/// clock, process id and name a delivery names its entry after.
pub trait MaildirIo:
    Yields<FsPathMeta>
    + Yields<FsPathRename>
    + Yields<FsPathCanonicalize>
    + Yields<FsDirRead>
    + Yields<FsDirCreate>
    + Yields<FsDirRemove>
    + Yields<FsDirSync>
    + Yields<FsFileRead>
    + Yields<FsFileWrite>
    + Yields<FsFileRemove>
    + Yields<FsFileCopy>
    + Yields<FsFileSync>
    + Yields<TimeWall>
    + Yields<EnvPidGet>
    + Yields<EnvHostnameGet>
{
}

impl<V> MaildirIo for V where
    V: Yields<FsPathMeta>
        + Yields<FsPathRename>
        + Yields<FsPathCanonicalize>
        + Yields<FsDirRead>
        + Yields<FsDirCreate>
        + Yields<FsDirRemove>
        + Yields<FsDirSync>
        + Yields<FsFileRead>
        + Yields<FsFileWrite>
        + Yields<FsFileRemove>
        + Yields<FsFileCopy>
        + Yields<FsFileSync>
        + Yields<TimeWall>
        + Yields<EnvPidGet>
        + Yields<EnvHostnameGet>
{
}

/// The error of a request on `path`, for `map_err`.
pub(crate) fn at(path: &MaildirFsPath) -> impl FnOnce(FsError) -> MaildirFsError + '_ {
    move |err| MaildirFsError::new(path.clone(), err)
}

/// Whether `path` is of `kind`, symbolic links followed.
///
/// Any failure but an interruption reads as no: a path that cannot be
/// reached is no Maildir file or folder to work on.
pub(crate) async fn is_kind<V: MaildirIo>(
    io: Io<V>,
    path: &MaildirFsPath,
    kind: FsKind,
) -> Result<bool, MaildirFsError> {
    match io.path_meta(path.as_str()).await {
        Ok(meta) => Ok(meta.kind == kind),
        Err(FsError::Interrupted) => Err(at(path)(FsError::Interrupted)),
        Err(_) => Ok(false),
    }
}

/// The entries of the directory `path`, none when it is missing.
pub(crate) async fn dir_entries<V: MaildirIo>(
    io: Io<V>,
    path: &MaildirFsPath,
) -> Result<Vec<FsDirEntry>, MaildirFsError> {
    match io.dir_read(path.as_str()).await {
        Ok(entries) => Ok(entries),
        Err(FsError::NotFound) => Ok(Vec::new()),
        Err(err) => Err(at(path)(err)),
    }
}

/// Creates the empty file `path` in the `tmp/` directory `tmp`, refusing
/// to replace a file there ([`FsError::AlreadyExists`]): the check and
/// the creation are one step, so the name is this operation's alone.
///
/// A `tmp/` gone since the Maildir was loaded (an empty-directory
/// pruner, a sync or backup tool, a Maildir kept in git) fails the
/// creation with [`FsError::NotFound`]: `tmp/` and its missing parents
/// are then created and the creation asked once more. The request
/// carries no byte, so asking it again costs no copy of a message.
pub(crate) async fn tmp_file_create<V: MaildirIo>(
    io: Io<V>,
    tmp: &MaildirFsPath,
    path: &MaildirFsPath,
) -> Result<(), MaildirFsError> {
    let params = || FsFileWriteParams {
        path: path.as_str().into(),
        bytes: Vec::new(),
        mode: FsFileWriteMode::CreateNew,
        private: false,
    };

    match io.file_write(params()).await {
        Err(FsError::NotFound) => (),
        reply => return reply.map_err(at(path)),
    }

    io.dir_create(tmp.as_str()).await.map_err(at(tmp))?;
    io.file_write(params()).await.map_err(at(path))
}

/// Writes `bytes` as the whole file `path`, which [`tmp_file_create`]
/// created: the bytes are handed to the host as they are, never copied.
///
/// A write failing but for an interruption removes the file, as
/// [`tmp_discard`] does, before failing naming it.
pub(crate) async fn tmp_file_write<V: MaildirIo>(
    io: Io<V>,
    path: &MaildirFsPath,
    bytes: Vec<u8>,
) -> Result<(), MaildirFsError> {
    let params = FsFileWriteParams {
        path: path.as_str().into(),
        bytes,
        mode: FsFileWriteMode::Create,
        private: false,
    };

    let err = match io.file_write(params).await {
        Ok(()) => return Ok(()),
        Err(err) => at(path)(err),
    };

    if !err.is_interrupted() {
        tmp_discard(io, path).await?;
    }

    Err(err)
}

/// Flushes `tmp`, the file this operation wrote under `tmp/`, to stable
/// storage.
///
/// A flush failing but for an interruption removes the file, as
/// [`tmp_discard`] does, before failing naming it.
pub(crate) async fn tmp_file_sync<V: MaildirIo>(
    io: Io<V>,
    tmp: &MaildirFsPath,
) -> Result<(), MaildirFsError> {
    let err = match io.file_sync(tmp.as_str()).await {
        Ok(()) => return Ok(()),
        Err(err) => at(tmp)(err),
    };

    if !err.is_interrupted() {
        tmp_discard(io, tmp).await?;
    }

    Err(err)
}

/// Fails with [`FsError::AlreadyExists`] naming `path` when something is
/// there, symbolic links followed.
///
/// [`FsPathRename`] replaces a file at its target and the filesystem
/// group has no rename refusing to, so this probe is how a delivery
/// keeps from replacing an entry. It narrows the race with another
/// process taking the name between the probe and the rename; it does not
/// close it.
pub(crate) async fn path_free<V: MaildirIo>(
    io: Io<V>,
    path: &MaildirFsPath,
) -> Result<(), MaildirFsError> {
    match io.path_meta(path.as_str()).await {
        Ok(_) => Err(MaildirFsError::new(path.clone(), FsError::AlreadyExists)),
        Err(FsError::NotFound) => Ok(()),
        Err(err) => Err(at(path)(err)),
    }
}

/// Renames `tmp`, the file this delivery wrote under `tmp/`, to `path`,
/// unless [`path_free`] finds something there: `tmp` is then removed and
/// the delivery fails naming `path`.
///
/// A `path` that is `tmp` itself, a delivery into `tmp/`, is renamed
/// onto itself, which changes nothing. The rename is [`tmp_replace`]'s.
pub(crate) async fn tmp_rename<V: MaildirIo>(
    io: Io<V>,
    tmp: &MaildirFsPath,
    path: &MaildirFsPath,
) -> Result<(), MaildirFsError> {
    if tmp != path
        && let Err(err) = path_free(io, path).await
    {
        if !err.is_interrupted() {
            tmp_discard(io, tmp).await?;
        }
        return Err(err);
    }

    tmp_replace(io, tmp, path).await
}

/// Renames `tmp`, the file this operation wrote under `tmp/`, onto
/// `path`, replacing a file there.
///
/// A rename failing but for an interruption removes `tmp`, as
/// [`tmp_discard`] does, before failing naming it.
pub(crate) async fn tmp_replace<V: MaildirIo>(
    io: Io<V>,
    tmp: &MaildirFsPath,
    path: &MaildirFsPath,
) -> Result<(), MaildirFsError> {
    let err = match rename(io, tmp, path).await {
        Ok(()) => return Ok(()),
        Err(err) => err,
    };

    if !err.is_interrupted() {
        tmp_discard(io, tmp).await?;
    }

    Err(err)
}

/// Removes `tmp`, the file a failed operation wrote under `tmp/`.
///
/// A removal failing leaves a stray file in `tmp/`, which is no message:
/// it is logged, and only an interruption fails. A file already gone is
/// removed.
pub(crate) async fn tmp_discard<V: MaildirIo>(
    io: Io<V>,
    tmp: &MaildirFsPath,
) -> Result<(), MaildirFsError> {
    match io.file_remove(tmp.as_str()).await {
        Ok(()) | Err(FsError::NotFound) => Ok(()),
        Err(FsError::Interrupted) => Err(at(tmp)(FsError::Interrupted)),
        Err(err) => {
            warn!("could not remove {tmp}: {err}");
            Ok(())
        }
    }
}

/// Renames `from` to `to`.
pub(crate) async fn rename<V: MaildirIo>(
    io: Io<V>,
    from: &MaildirFsPath,
    to: &MaildirFsPath,
) -> Result<(), MaildirFsError> {
    let reply = io.path_rename(from.as_str(), to.as_str()).await;
    reply.map_err(at(from))
}

/// Flushes the directory `path` to stable storage.
pub(crate) async fn dir_sync<V: MaildirIo>(
    io: Io<V>,
    path: &MaildirFsPath,
) -> Result<(), MaildirFsError> {
    io.dir_sync(path.as_str()).await.map_err(at(path))
}
