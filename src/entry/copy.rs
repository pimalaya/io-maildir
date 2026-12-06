//! I/O-free coroutine copying a Maildir entry to another Maildir.
//!
//! Copying is a fresh delivery into `target`: a brand-new Maildir
//! unique name is minted (from a [`MaildirUnique`], like
//! [`maildir_entry_store`]) instead of reusing the source basename.
//! Reusing the source name would carry folder-specific metadata baked
//! into it by other tools, e.g. mbsync's `,U=<uid>` infix valid only in
//! the source folder, into the destination, corrupting its sync state
//! and risking a silent overwrite of a same-named entry. The source
//! flags are preserved.
//!
//! It is a delivery in the other sense too: the bytes are copied into
//! the target `/tmp` and renamed into place, as [`maildir_entry_store`]
//! writes them. Nothing is ever enumerated under its final name before
//! every byte is behind it, so a process dying mid-copy leaves at worst
//! a stray file in `/tmp` rather than a truncated message in `/cur`.
//!
//! [`maildir_entry_store`]: crate::entry::store::maildir_entry_store
//!
//! # Example
//!
//! ```rust,no_run
//! use io_maildir::client::{MaildirClient, MaildirClientStd};
//!
//! let mut client = MaildirClientStd::new("/path/to/root");
//! let source = client.maildir_load("inbox").unwrap();
//! let target = client.maildir_load("archive").unwrap();
//!
//! let id = client
//!     .entry_copy("1700000000.1.M0P1.host", &source, &target, None)
//!     .unwrap();
//!
//! println!("copied as {id}");
//! ```

use core::{error::Error, fmt};

use alloc::string::String;

use io_free::{fs::FsError, io::Io};
use log::debug;

use crate::{
    coroutine::{
        MaildirFsError, MaildirIo, at, dir_sync, tmp_discard, tmp_file_create, tmp_file_sync,
        tmp_rename,
    },
    dovecot::{
        dovecot_allocate, load::MaildirDovecotLoadError, load::maildir_dovecot_load,
        store::MaildirDovecotStoreError,
    },
    entry::{
        MaildirUnique,
        locate::{MaildirEntryLocateError, MaildirEntryLocateOutput, maildir_entry_locate},
        mint_id,
    },
    flag::{MaildirFlags, has_keyword_letters},
    maildir::{Maildir, MaildirSubdir},
    options::MaildirOptions,
    path::MaildirFsPath,
};

/// Failure causes of [`maildir_entry_copy`].
#[derive(Clone, Debug)]
pub enum MaildirEntryCopyError {
    /// The source entry could not be located.
    Locate(MaildirEntryLocateError),
    /// The keyword file of the source could not be read.
    DovecotLoad(MaildirDovecotLoadError),
    /// The slots of the keywords could not be allocated in the target.
    DovecotStore(MaildirDovecotStoreError),
    /// A filesystem request of the delivery failed.
    Fs(MaildirFsError),
}

impl fmt::Display for MaildirEntryCopyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locate(err) => fmt::Display::fmt(err, f),
            Self::DovecotLoad(err) => fmt::Display::fmt(err, f),
            Self::DovecotStore(err) => fmt::Display::fmt(err, f),
            Self::Fs(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl Error for MaildirEntryCopyError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Locate(err) => err.source(),
            Self::DovecotLoad(err) => err.source(),
            Self::DovecotStore(err) => err.source(),
            Self::Fs(err) => err.source(),
        }
    }
}

impl From<MaildirEntryLocateError> for MaildirEntryCopyError {
    fn from(err: MaildirEntryLocateError) -> Self {
        Self::Locate(err)
    }
}

impl From<MaildirDovecotLoadError> for MaildirEntryCopyError {
    fn from(err: MaildirDovecotLoadError) -> Self {
        Self::DovecotLoad(err)
    }
}

impl From<MaildirDovecotStoreError> for MaildirEntryCopyError {
    fn from(err: MaildirDovecotStoreError) -> Self {
        Self::DovecotStore(err)
    }
}

impl From<MaildirFsError> for MaildirEntryCopyError {
    fn from(err: MaildirFsError) -> Self {
        Self::Fs(err)
    }
}

/// Copies the entry `id` of `source` into `target` under a name minted
/// from `unique`, returning the id the copy got; `None` target_subdir
/// keeps the source subdir.
///
/// The bytes are copied under the target's `tmp/`, flushed, renamed
/// into place, and the subdirectory is flushed. The source is left as it
/// is.
///
/// The copy replaces nothing: its file under `tmp/` is first created
/// empty, only when none is there (a `tmp/` gone since the load created
/// again, once), then the bytes copied over it, and a name taken in the
/// target subdirectory fails the copy with
/// [`FsError::AlreadyExists`] naming it, the file under `tmp/` removed.
/// The name is probed just before the rename, which narrows but does not
/// close the race with another process taking it. Each copy needs a
/// `unique` given to no other operation. A copy of the bytes, a flush or
/// a rename failing removes the file under `tmp/` too.
///
/// With [`MaildirOptions::dovecot_keywords`] set, the keyword letters of
/// a copy landing in `cur/` of another Maildir are renamed through the
/// target's own `dovecot-keywords` file, slots allocated there as a
/// store does, so every keyword keeps its meaning; a letter the source
/// file does not name is dropped, and a source file that cannot be read
/// fails the copy before anything lands. Otherwise the letters are
/// carried verbatim.
pub async fn maildir_entry_copy<V: MaildirIo>(
    io: Io<V>,
    id: &str,
    source: &Maildir,
    target: &Maildir,
    target_subdir: Option<MaildirSubdir>,
    options: &MaildirOptions,
    unique: &MaildirUnique,
) -> Result<String, MaildirEntryCopyError> {
    let located = maildir_entry_locate(io, source, id).await?;
    let subdir = target_subdir.unwrap_or(located.subdir.clone());
    let flags = transfer_flags::<_, MaildirEntryCopyError>(
        io, source, target, &subdir, &located, options, unique,
    );
    let flags = flags.await?;

    let id = mint_id(unique, target.separator);
    let tmp = target.tmp().join(&id);
    let path = target_path(target, &subdir, &id, &flags);

    tmp_file_create(io, &target.tmp(), &tmp).await?;

    let copied = io.file_copy(located.path.as_str(), tmp.as_str()).await;
    if let Err(err) = copied {
        if !matches!(err, FsError::Interrupted) {
            tmp_discard(io, &tmp).await?;
        }
        return Err(at(&located.path)(err).into());
    }

    tmp_file_sync(io, &tmp).await?;
    tmp_rename(io, &tmp, &path).await?;
    dir_sync(io, &target.subdir(&subdir)).await?;

    debug!("copied entry as {id}");
    Ok(id)
}

/// The flags an entry `located` in `source` lands with in `subdir` of
/// `target`, a copy or a move.
///
/// With [`MaildirOptions::dovecot_keywords`] set, the keyword letters of
/// an entry landing in `cur/` of another Maildir are renamed through the
/// target's own `dovecot-keywords` file, slots allocated there as a
/// store does (the file stored when it grows, its temporary file named
/// after `unique`), so every keyword keeps its meaning; a letter the
/// source file does not name is dropped. The source's file must be read
/// for it: read as empty, it would name none of the letters. An entry
/// carrying no keyword letter keeps its letters without reading it, as
/// does every entry when the option is unset, and one whose letters the
/// source file names none of drops them without reading the target's.
pub(crate) async fn transfer_flags<V: MaildirIo, E>(
    io: Io<V>,
    source: &Maildir,
    target: &Maildir,
    subdir: &MaildirSubdir,
    located: &MaildirEntryLocateOutput,
    options: &MaildirOptions,
    unique: &MaildirUnique,
) -> Result<MaildirFlags, E>
where
    E: From<MaildirDovecotLoadError> + From<MaildirDovecotStoreError>,
{
    let entry = source.entry(located.path.clone());

    let verbatim = !options.dovecot_keywords
        || source.path() == target.path()
        || *subdir != MaildirSubdir::Cur
        || !has_keyword_letters(&entry);

    if verbatim {
        return Ok(located.flags.clone());
    }

    let table = maildir_dovecot_load(io, source).await?;
    let keywords = MaildirFlags::with_dovecot(&entry, &table).drain_keywords();
    let mut flags: MaildirFlags = located.flags.iter().cloned().collect();

    if keywords.is_empty() {
        return Ok(flags);
    }

    let letters = dovecot_allocate(io, target, &keywords, unique).await?;
    flags.extend_letters(letters);
    Ok(flags)
}

/// The path an entry named `id` lands at in `subdir` of `target`, only
/// `cur/` carrying `flags`.
pub(crate) fn target_path(
    target: &Maildir,
    subdir: &MaildirSubdir,
    id: &str,
    flags: &MaildirFlags,
) -> MaildirFsPath {
    match subdir {
        MaildirSubdir::Cur => {
            let name = format!("{id}{}2,{flags}", target.separator);
            target.cur().join(&name)
        }
        MaildirSubdir::New => target.new().join(id),
        MaildirSubdir::Tmp => target.tmp().join(id),
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use io_free::fs::{Fs, FsError, FsKind};

    use crate::{coroutine::script::*, entry::copy::*};

    const IO: Io<Fs> = Io::new();

    fn source() -> Maildir {
        Maildir::from_path("root/src")
    }

    fn target() -> Maildir {
        Maildir::from_path("root/dst")
    }

    /// The steps locating the entry `id` of `root/src` at `path` in
    /// `cur/`.
    fn locate(id: &str, path: &str) -> Vec<Step> {
        let probes =
            ["new", "tmp", "cur"].map(|subdir| Ask::meta(&format!("root/src/{subdir}/{id}")));
        let mut steps: Vec<Step> = probes.map(|ask| ask.fail(FsError::NotFound)).into();
        steps.extend([
            Ask::dir_read("root/src/new").then(entries(&[])),
            Ask::dir_read("root/src/cur").then(entries(&[(&path[13..], FsKind::File)])),
        ]);
        steps
    }

    /// Copies the entry `abc` of `root/src` to `root/dst`, answered
    /// `steps`.
    fn copy(steps: &[Step]) -> Result<String, MaildirEntryCopyError> {
        let (source, target) = (source(), target());
        let options = MaildirOptions::default();
        let unique = unique();
        let coroutine = maildir_entry_copy(IO, "abc", &source, &target, None, &options, &unique);

        script(coroutine, steps)
    }

    #[test]
    fn cur_copy_stages_in_tmp_mints_fresh_id_and_preserves_flags() {
        let id = "1700000000.abc.host,U=999";
        let path = "root/src/cur/1700000000.abc.host,U=999:2,FS";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let final_path = "root/dst/cur/1.#4M2P3.host:2,FS";
        let mut steps = locate(id, path);
        steps.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).done(),
            Ask::meta(final_path).fail(FsError::NotFound),
            Ask::rename(staged, final_path).done(),
            Ask::dir_sync("root/dst/cur").done(),
        ]);

        let (source, target) = (source(), target());
        let options = MaildirOptions::default();
        let unique = unique();
        let coroutine = maildir_entry_copy(IO, id, &source, &target, None, &options, &unique);

        let id = script(coroutine, &steps).unwrap();
        assert_eq!(id, "1.#4M2P3.host");
    }

    #[test]
    fn a_name_taken_in_the_target_fails_the_copy_and_removes_the_tmp_file() {
        let path = "root/src/cur/abc:2,S";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let final_path = "root/dst/cur/1.#4M2P3.host:2,S";
        let mut steps = locate("abc", path);
        steps.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).done(),
            Ask::meta(final_path).then(Reply::Kind(FsKind::File)),
            Ask::file_remove(staged).done(),
        ]);

        let MaildirEntryCopyError::Fs(err) = copy(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::AlreadyExists), "{err:?}");
        assert_eq!(err.path.as_str(), final_path);
    }

    #[test]
    fn a_failed_copy_removes_its_tmp_file_and_names_the_source() {
        let path = "root/src/cur/abc:2,S";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let mut steps = locate("abc", path);
        steps.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).fail(FsError::NotFound),
            Ask::file_remove(staged).done(),
        ]);

        let MaildirEntryCopyError::Fs(err) = copy(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::NotFound), "{err:?}");
        assert_eq!(err.path.as_str(), path);
    }

    #[test]
    fn a_sync_failing_removes_the_tmp_file() {
        let path = "root/src/cur/abc:2,S";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let mut steps = locate("abc", path);
        steps.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).fail(FsError::PermissionDenied),
            Ask::file_remove(staged).done(),
        ]);

        let MaildirEntryCopyError::Fs(err) = copy(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), staged);
    }

    #[test]
    fn a_rename_failing_removes_the_tmp_file() {
        let path = "root/src/cur/abc:2,S";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let final_path = "root/dst/cur/1.#4M2P3.host:2,S";
        let mut steps = locate("abc", path);
        steps.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).done(),
            Ask::meta(final_path).fail(FsError::NotFound),
            Ask::rename(staged, final_path).fail(FsError::PermissionDenied),
            Ask::file_remove(staged).done(),
        ]);

        let MaildirEntryCopyError::Fs(err) = copy(&steps).unwrap_err() else {
            panic!("expected a filesystem error");
        };
        assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
        assert_eq!(err.path.as_str(), staged);
    }

    #[test]
    fn a_tmp_file_that_cannot_be_removed_keeps_the_error_of_the_copy() {
        let path = "root/src/cur/abc:2,S";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let final_path = "root/dst/cur/1.#4M2P3.host:2,S";
        let mut sync = locate("abc", path);
        sync.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).fail(FsError::PermissionDenied),
            Ask::file_remove(staged).fail(FsError::failed(fmt::Error)),
        ]);
        let mut rename = locate("abc", path);
        rename.extend([
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).done(),
            Ask::meta(final_path).fail(FsError::NotFound),
            Ask::rename(staged, final_path).fail(FsError::PermissionDenied),
            Ask::file_remove(staged).fail(FsError::failed(fmt::Error)),
        ]);

        for steps in [sync, rename] {
            let MaildirEntryCopyError::Fs(err) = copy(&steps).unwrap_err() else {
                panic!("expected a filesystem error");
            };
            assert!(matches!(err.err, FsError::PermissionDenied), "{err:?}");
            assert_eq!(err.path.as_str(), staged);
        }
    }

    #[test]
    fn a_target_tmp_gone_is_created_before_the_copy() {
        let path = "root/src/cur/abc:2,S";
        let staged = "root/dst/tmp/1.#4M2P3.host";
        let final_path = "root/dst/cur/1.#4M2P3.host:2,S";
        let mut steps = locate("abc", path);
        steps.extend([
            Ask::file_create(staged).fail(FsError::NotFound),
            Ask::dir_create("root/dst/tmp").done(),
            Ask::file_create(staged).done(),
            Ask::file_copy(path, staged).done(),
            Ask::file_sync(staged).done(),
            Ask::meta(final_path).fail(FsError::NotFound),
            Ask::rename(staged, final_path).done(),
            Ask::dir_sync("root/dst/cur").done(),
        ]);

        assert_eq!(copy(&steps).unwrap(), "1.#4M2P3.host");
    }

    #[test]
    fn a_copy_of_a_missing_entry_fails_before_any_change() {
        let (source, target) = (source(), target());
        let options = MaildirOptions::default();
        let unique = unique();
        let coroutine = maildir_entry_copy(IO, "abc", &source, &target, None, &options, &unique);

        let run = tree(coroutine, &[&[]]);
        assert!(matches!(run.output, Err(MaildirEntryCopyError::Locate(_))));
        let change = |ask: &Ask| !matches!(ask, Ask::Meta(_) | Ask::DirRead(_));
        assert!(!run.asks.iter().any(change), "{:?}", run.asks);
    }
}
