//! # Maildir std client
//!
//! [`MaildirClientStd`], the blocking implementation of [`MaildirClient`],
//! answering every request with pimalaya-stream's [`FsHost`].

use core::{future::Future, pin::pin};

use alloc::{collections::BTreeSet, vec::Vec};

use std::thread;

use io_free::{
    buffer::ReadBufferNone,
    fs::{Fs, FsOutput, FsYield},
    pump::{Pump, PumpState},
};
use pimalaya_stream::fs::FsHost;

use crate::{
    client::{IO, MaildirClient, error::MaildirClientError},
    dovecot::dovecot_table,
    entry::{
        MaildirEntry, MaildirFullEntry, MaildirUnique,
        read::{MaildirEntryReadError, entry_read},
    },
    maildir::{Maildir, SEPARATOR},
    options::MaildirOptions,
    path::MaildirFsPath,
    store::MaildirStore,
};

/// Std-blocking Maildir client: a [`MaildirStore`] and its options,
/// every request answered with pimalaya-stream's [`FsHost`].
#[derive(Debug)]
pub struct MaildirClientStd {
    /// Filesystem root, layout (fs / Maildir++) and info separator.
    pub store: MaildirStore,
    /// Where custom keywords live, and which headers a read strips.
    pub options: MaildirOptions,
    /// Acknowledge the sync requests without flushing anything.
    ///
    /// Off by default: a delivery reported done is on stable storage, at
    /// the cost of two flushes each. On, a bulk import runs at the speed
    /// of the page cache, and a power cut may lose or truncate the
    /// entries delivered shortly before it.
    pub skip_sync: bool,
    host: FsHost,
}

impl MaildirClientStd {
    /// Builds a client rooted at `root` in fs layout without filesystem
    /// checks. Flip `client.store.maildirpp = true` for Maildir++.
    ///
    /// The info separator of the store is the colon, and `;` on Windows,
    /// whose filesystems reserve the colon.
    pub fn new(root: impl Into<MaildirFsPath>) -> Self {
        let separator = if cfg!(windows) { ';' } else { SEPARATOR };

        Self {
            store: MaildirStore {
                root: root.into(),
                maildirpp: false,
                separator,
            },
            options: MaildirOptions::default(),
            skip_sync: false,
            host: Default::default(),
        }
    }

    /// Reads `entries`, listed from `maildir`, as
    /// [`MaildirClient::entry_read_many`] does, spread over
    /// [`std::thread::available_parallelism`] threads, each answering
    /// its reads with a host of its own.
    pub fn entry_read_many_par(
        &mut self,
        maildir: &Maildir,
        entries: &[MaildirEntry],
    ) -> Result<BTreeSet<MaildirFullEntry>, MaildirClientError> {
        if entries.len() <= 1 {
            return self.entry_read_many(maildir, entries);
        }

        let dovecot = self.options.dovecot_keywords;
        let table = self.run(dovecot_table(IO, maildir, dovecot))?;

        let threads = thread::available_parallelism().map_or(8, |n| n.get());
        let threads = threads.min(entries.len());
        let chunk_size = entries.len().div_ceil(threads);
        let (options, skip_sync) = (&self.options, self.skip_sync);
        let table = &table;

        thread::scope(|scope| {
            let mut handles = Vec::with_capacity(threads);

            for chunk in entries.chunks(chunk_size) {
                handles.push(scope.spawn(move || {
                    let mut host = FsHost::new();
                    let mut read = Vec::with_capacity(chunk.len());

                    for entry in chunk {
                        let coroutine = entry_read(IO, entry, table, options);
                        let full = pump(&mut host, skip_sync, coroutine);
                        read.push(full.map_err(MaildirEntryReadError::from)?);
                    }

                    Ok::<_, MaildirEntryReadError>(read)
                }));
            }

            let mut out = BTreeSet::new();

            for handle in handles {
                out.extend(handle.join().expect("maildir worker thread panicked")?);
            }

            Ok(out)
        })
    }
}

impl MaildirClient for MaildirClientStd {
    fn run<F, T, E>(&mut self, coroutine: F) -> Result<T, MaildirClientError>
    where
        F: Future<Output = Result<T, E>>,
        MaildirClientError: From<E>,
    {
        Ok(pump(&mut self.host, self.skip_sync, coroutine)?)
    }

    fn store(&self) -> &MaildirStore {
        &self.store
    }

    fn options(&self) -> &MaildirOptions {
        &self.options
    }

    fn unique(&mut self) -> MaildirUnique {
        MaildirUnique::draw()
    }
}

/// Runs `coroutine` to completion over [`Fs`], answering its requests
/// with `host`, and its syncs done without flushing when `skip_sync`.
fn pump<F: Future>(host: &mut FsHost, skip_sync: bool, coroutine: F) -> F::Output {
    let coroutine = pin!(coroutine);
    let mut buffer = ReadBufferNone::default();
    let mut pump = Pump::<Fs, _, _>::new(coroutine, &mut buffer);

    loop {
        match pump.resume() {
            PumpState::Complete(output) => break output,
            PumpState::Yielded {
                request: FsYield::FileSync(_),
                answer,
            } if skip_sync => answer.reply(FsOutput::FileSync(Ok(()))),
            PumpState::Yielded {
                request: FsYield::DirSync(_),
                answer,
            } if skip_sync => answer.reply(FsOutput::DirSync(Ok(()))),
            PumpState::Yielded { request, answer } => host.answer(request, answer),
        }
    }
}
