//! File transfers as raw frames under credit.
//!
//! An upload belongs to the sandbox under its open's idempotency key: the reader applies its
//! bytes in frame order and never waits for a disk; one blocking job at a time writes its queue
//! and grants credit as it writes, so a frozen or slow filesystem stalls that upload alone. A
//! download belongs to its connection: it reads one chunk at a time, only as far as the host's
//! credit allows, and ends behind its last bytes. No transfer calls `fsync`.
//!
//! An open file keeps its transfer's place among those that may be open, whoever holds it: a place
//! comes free when the file is closed, not when somebody stopped waiting for it.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_agent_state::{CreditError, DownloadCredit, UploadCredit};
use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    GuestFrame, TransferEndedFrame, TransferFailedFrame, TransferResult,
};
use bytes::{Bytes, BytesMut};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use tokio::sync::{OwnedSemaphorePermit, watch};

use crate::error::{internal, invalid};
use crate::frames::file_output;
use crate::platform::{DownloadSource, UploadSink};
use crate::writer::{Credit, CreditOf, Frame, Outbox};

/// A download reads this much at a time.
pub(crate) const DOWNLOAD_CHUNK: u64 = 256 * 1024;
/// Upload frames below this are gathered into one buffer before a write.
const GATHER_BELOW: usize = 16 * 1024;
/// The most bytes gathered into one buffer.
const GATHERED: usize = 256 * 1024;

/// Lowercase hex of a digest.
pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0xf)]));
    }
    out
}

/// An upload's open file, and its place among the open transfers.
pub(crate) struct OpenSink {
    pub(crate) sink: Box<dyn UploadSink>,
    pub(crate) place: OwnedSemaphorePermit,
}

impl OpenSink {
    /// Gives the file up, on the blocking pool, and its place with it.
    pub(crate) fn abort(self) {
        tokio::task::spawn_blocking(move || {
            self.sink.abort();
            drop(self.place);
        });
    }

    /// Gives the file up and answers its place, for the next transfer.
    pub(crate) fn give_up(self) -> OwnedSemaphorePermit {
        let sink = self.sink;
        tokio::task::spawn_blocking(move || sink.abort());
        self.place
    }
}

/// A download's open file, and its place among the open transfers.
pub(crate) struct OpenSource {
    pub(crate) source: Box<dyn DownloadSource>,
    pub(crate) place: OwnedSemaphorePermit,
}

/// How an upload's writer ended it.
pub(crate) enum TransferEnd {
    /// Its last byte was written and committed.
    Done(TransferResult),
    /// It failed; nothing is remembered.
    Failed(AgentError),
}

/// The connection an upload is attached to.
pub(crate) struct Client<G> {
    pub(crate) connection: u64,
    pub(crate) outbox: Outbox,
    credit: Arc<Credit>,
    /// Holds the connection open for the upload's end, once its last byte came.
    _last: Option<G>,
}

/// An upload: its credit, its queue, its file and the connection it is attached to. `G` holds that
/// connection open.
pub(crate) struct Upload<G> {
    pub(crate) transfer_id: u64,
    pub(crate) key: String,
    state: Mutex<UploadState<G>>,
}

impl<G> std::fmt::Debug for Upload<G> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upload")
            .field("transfer_id", &self.transfer_id)
            .field("key", &self.key)
            .finish()
    }
}

struct UploadState<G> {
    credit: UploadCredit,
    queue: VecDeque<(u64, Bytes)>,
    eof: bool,
    /// The file, while no job writes it.
    sink: Option<OpenSink>,
    hasher: Option<Sha256>,
    job_running: bool,
    ended: bool,
    client: Option<Client<G>>,
}

/// What the reader does after a file frame.
#[derive(Debug)]
pub(crate) enum InputStep {
    /// Nothing more.
    Queued,
    /// Start the upload's writer job.
    StartJob,
    /// The frame broke the upload.
    Broken(AgentError),
    /// The upload is not this connection's any more, which was told so: another one has it, or
    /// it ended.
    Gone,
}

/// What an upload answers the connection that opens it.
#[derive(Clone, Debug)]
pub(crate) struct Opened {
    /// The offset of the next byte it takes.
    pub(crate) offset: u64,
    /// The offset the host may send up to.
    pub(crate) up_to: u64,
    pub(crate) credit: Arc<Credit>,
}

impl<G> Upload<G> {
    pub(crate) fn new(
        transfer_id: u64,
        key: &str,
        sink: OpenSink,
        window: u64,
        digest: bool,
    ) -> Upload<G> {
        Upload {
            transfer_id,
            key: key.to_string(),
            state: Mutex::new(UploadState {
                credit: UploadCredit::new(window),
                queue: VecDeque::new(),
                eof: false,
                sink: Some(sink),
                hasher: digest.then(Sha256::new),
                job_running: false,
                ended: false,
                client: None,
            }),
        }
    }

    /// Attaches the upload to a connection. One whose last byte came holds it open with what
    /// `hold` gives. Answers too the other connection that it was taken from.
    pub(crate) fn attach(
        &self,
        connection: u64,
        outbox: Outbox,
        hold: impl FnOnce() -> G,
    ) -> (Opened, Option<Client<G>>) {
        let mut state = self.state.lock();
        let up_to = state.credit.granted();
        let credit = Credit::new(CreditOf::Upload(self.transfer_id), up_to);
        let before = state.client.take();
        state.client = Some(Client {
            connection,
            outbox,
            credit: Arc::clone(&credit),
            _last: state.eof.then(hold),
        });
        let opened = Opened {
            offset: state.credit.received(),
            up_to,
            credit,
        };
        (
            opened,
            before.filter(|client| client.connection != connection),
        )
    }

    /// Detaches the upload from `connection`, if it is attached there; with `unfinished`, only one
    /// whose last byte did not come.
    pub(crate) fn detach(&self, connection: u64, unfinished: bool) -> bool {
        let mut state = self.state.lock();
        let is_there = (state.client.as_ref()).is_some_and(|at| at.connection == connection);
        if !is_there || (unfinished && state.eof) {
            return false;
        }
        state.client = None;
        true
    }

    /// Whether the upload is attached to `connection`.
    pub(crate) fn held_by(&self, connection: u64) -> bool {
        let state = self.state.lock();
        (state.client.as_ref()).is_some_and(|at| at.connection == connection)
    }

    /// Takes a frame of bytes at `offset` from `connection` (the reader's step, which never
    /// waits).
    pub(crate) fn receive(
        &self,
        connection: u64,
        offset: u64,
        data: Bytes,
        eof: bool,
        hold: impl FnOnce() -> G,
    ) -> InputStep {
        let mut state = self.state.lock();
        let is_there = (state.client.as_ref()).is_some_and(|at| at.connection == connection);
        if state.ended || !is_there {
            return InputStep::Gone;
        }
        let skip = match state.credit.receive(offset, data.len() as u64) {
            Ok(skip) => skip,
            Err(CreditError::PastCredit { credit }) => {
                return InputStep::Broken(invalid(format!(
                    "bytes past the upload's credit of {credit}"
                )));
            }
            Err(CreditError::Gap { received }) => {
                return InputStep::Broken(invalid(format!(
                    "bytes past a gap: the upload holds {received}"
                )));
            }
        };
        let skip = usize::try_from(skip).unwrap_or(data.len()).min(data.len());
        if skip < data.len() {
            if state.eof {
                return InputStep::Broken(invalid("bytes past the upload's end"));
            }
            state
                .queue
                .push_back((offset + skip as u64, data.slice(skip..)));
        }
        if eof && !state.eof && offset + data.len() as u64 >= state.credit.received() {
            state.eof = true;
            if let Some(client) = &mut state.client {
                client._last = Some(hold());
            }
        }
        if !state.job_running && (!state.queue.is_empty() || state.eof) {
            state.job_running = true;
            InputStep::StartJob
        } else {
            InputStep::Queued
        }
    }

    /// Ends the upload: no byte is taken or written any more. Answers its file, unless a job
    /// writes it and gives it up itself, and the connection to tell. None where it ended before.
    pub(crate) fn end(&self) -> Option<(Option<OpenSink>, Option<Client<G>>)> {
        let mut state = self.state.lock();
        if std::mem::replace(&mut state.ended, true) {
            return None;
        }
        state.queue.clear();
        Some((state.sink.take(), state.client.take()))
    }

    /// Ends an upload that no connection has and no job writes, for its place.
    pub(crate) fn reclaim(&self) -> Option<OpenSink> {
        let mut state = self.state.lock();
        if state.ended || state.client.is_some() || state.job_running {
            return None;
        }
        let sink = state.sink.take()?;
        state.ended = true;
        state.queue.clear();
        Some(sink)
    }

    /// What the writer job does next: the queued bytes, as few writes as they allow.
    fn next_batch(&self) -> Option<Batch> {
        let mut state = self.state.lock();
        let commits = state.eof && state.queue.is_empty();
        let sink = match state.ended || (state.queue.is_empty() && !commits) {
            true => None,
            false => state.sink.take(),
        };
        let Some(sink) = sink else {
            state.job_running = false;
            return None;
        };
        Some(Batch {
            writes: gather(&mut state.queue),
            sink,
            hasher: state.hasher.take(),
            commits,
        })
    }

    /// `bytes` more were written into the file, which a later batch goes on with. Gives the file
    /// back where the upload ended meanwhile.
    fn wrote(&self, bytes: u64, sink: OpenSink, hasher: Option<Sha256>) -> Option<OpenSink> {
        let mut state = self.state.lock();
        if state.ended {
            state.job_running = false;
            return Some(sink);
        }
        state.sink = Some(sink);
        state.hasher = hasher;
        state.credit.wrote(bytes);
        let up_to = state.credit.granted();
        if let Some(client) = &state.client {
            client.outbox.raise(&client.credit, up_to);
        }
        None
    }

    fn received(&self) -> u64 {
        self.state.lock().credit.received()
    }
}

/// What the writer job does at once.
struct Batch {
    writes: Vec<(u64, Bytes)>,
    sink: OpenSink,
    hasher: Option<Sha256>,
    /// Every byte is written: the file is committed.
    commits: bool,
}

/// Takes the queue, short frames that follow each other in one buffer.
fn gather(queue: &mut VecDeque<(u64, Bytes)>) -> Vec<(u64, Bytes)> {
    let mut writes = Vec::with_capacity(queue.len().min(64));
    let mut short: Option<(u64, Vec<u8>)> = None;
    for (offset, data) in queue.drain(..) {
        if let Some((start, gathered)) = &mut short
            && data.len() < GATHER_BELOW
            && *start + gathered.len() as u64 == offset
            && gathered.len() + data.len() <= GATHERED
        {
            gathered.extend_from_slice(&data);
            continue;
        }
        writes.extend(short.take().map(|(at, bytes)| (at, Bytes::from(bytes))));
        if data.len() < GATHER_BELOW {
            short = Some((offset, data.to_vec()));
        } else {
            writes.push((offset, data));
        }
    }
    writes.extend(short.map(|(at, bytes)| (at, Bytes::from(bytes))));
    writes
}

/// Runs an upload's writer job: writes its queue in batches on the blocking pool, grants credit
/// as it writes, and commits after the last byte. Answers how the upload ended, or `None` while
/// it waits for more bytes and where it was ended meanwhile.
pub(crate) async fn write_job<G: Send + 'static>(upload: Arc<Upload<G>>) -> Option<TransferEnd> {
    loop {
        let batch = upload.next_batch()?;
        if batch.commits {
            return Some(commit(&upload, batch).await);
        }
        let written: u64 = (batch.writes.iter())
            .map(|(_, data)| data.len() as u64)
            .sum();
        let outcome = tokio::task::spawn_blocking(move || {
            let Batch {
                writes,
                mut sink,
                mut hasher,
                ..
            } = batch;
            for (offset, data) in &writes {
                if let Err(error) = sink.sink.write_at(*offset, data) {
                    sink.sink.abort();
                    return Err(error);
                }
                if let Some(hasher) = &mut hasher {
                    hasher.update(data);
                }
            }
            Ok((sink, hasher))
        })
        .await;
        match outcome {
            Ok(Ok((sink, hasher))) => {
                if let Some(sink) = upload.wrote(written, sink, hasher) {
                    sink.abort();
                    return None;
                }
            }
            Ok(Err(error)) => {
                return Some(TransferEnd::Failed(internal(format!(
                    "cannot write the upload: {error}"
                ))));
            }
            Err(_) => return Some(TransferEnd::Failed(internal("the upload's writer stopped"))),
        }
    }
}

async fn commit<G>(upload: &Upload<G>, batch: Batch) -> TransferEnd {
    let Batch { sink, hasher, .. } = batch;
    let committed = tokio::task::spawn_blocking(move || {
        let result = sink.sink.commit();
        drop(sink.place);
        result
    })
    .await;
    match committed {
        Ok(Ok(())) => TransferEnd::Done(TransferResult {
            bytes: upload.received(),
            sha256: hasher.map(|hasher| hex(&hasher.finalize())),
        }),
        Ok(Err(error)) => {
            TransferEnd::Failed(internal(format!("cannot commit the upload: {error}")))
        }
        Err(_) => TransferEnd::Failed(internal("the upload's writer stopped")),
    }
}

/// The frame that tells an upload's client how it ended.
pub(crate) fn end_frame(transfer_id: u64, end: TransferEnd) -> GuestFrame {
    match end {
        TransferEnd::Done(result) => GuestFrame::TransferEnded(TransferEndedFrame {
            transfer_id,
            result,
        }),
        TransferEnd::Failed(error) => {
            GuestFrame::TransferFailed(TransferFailedFrame { transfer_id, error })
        }
    }
}

/// A download: the host's credit for it, which the reader raises.
#[derive(Debug)]
pub(crate) struct Download {
    pub(crate) transfer_id: u64,
    credit: Mutex<DownloadCredit>,
    /// The host gave it up: it sends no more, and no end.
    stopped: AtomicBool,
    changed: watch::Sender<u64>,
}

impl Download {
    pub(crate) fn new(transfer_id: u64, offset: u64, end: u64, window: u64) -> Download {
        Download {
            transfer_id,
            credit: Mutex::new(DownloadCredit::new(offset, end, window)),
            stopped: AtomicBool::new(false),
            changed: watch::channel(0).0,
        }
    }

    /// The host raised its credit.
    pub(crate) fn grant(&self, up_to: u64) {
        self.credit.lock().grant(up_to);
        self.wake();
    }

    /// The host gave the download up.
    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.wake();
    }

    fn wake(&self) {
        self.changed
            .send_modify(|version| *version = version.wrapping_add(1));
    }
}

/// Sends a download's bytes within the host's credit, then its end behind the last bytes.
pub(crate) async fn send_download(
    download: Arc<Download>,
    source: OpenSource,
    digest: bool,
    outbox: Outbox,
) {
    let OpenSource { source, place } = source;
    let end = download_end(&download, source, digest, &outbox).await;
    // The file is closed.
    drop(place);
    if let Some(end) = end
        && let Ok(bytes) = crate::frames::encode_guest(&end_frame(download.transfer_id, end))
    {
        let _ = outbox.send_file(Frame::Whole(bytes)).await;
    }
}

/// How a download ended; `None` where its connection did first, or the host gave it up.
async fn download_end(
    download: &Download,
    source: Box<dyn DownloadSource>,
    digest: bool,
    outbox: &Outbox,
) -> Option<TransferEnd> {
    let mut changes = download.changed.subscribe();
    let mut reading = Reading::new(source, digest);
    let mut moved = 0u64;
    loop {
        let (offset, want, done) = {
            let credit = download.credit.lock();
            (
                credit.sent(),
                credit.sendable(DOWNLOAD_CHUNK),
                credit.done(),
            )
        };
        if download.stopped.load(Ordering::Acquire) {
            return None;
        }
        if done {
            break;
        }
        if want == 0 {
            tokio::select! {
                changed = changes.changed() => changed.ok()?,
                () = outbox.closed() => return None,
            }
            continue;
        }
        let read = tokio::task::spawn_blocking(move || {
            let chunk = reading.chunk(offset, want);
            (reading, chunk)
        });
        let Ok((reader, read)) = read.await else {
            return Some(TransferEnd::Failed(internal(
                "the download's reader stopped",
            )));
        };
        reading = reader;
        let data = match read {
            Ok(data) => data,
            Err(error) => {
                return Some(TransferEnd::Failed(internal(format!(
                    "cannot read the file: {error}"
                ))));
            }
        };
        let read = data.len() as u64;
        if read > 0 {
            let frame = file_output(download.transfer_id, offset, data).ok()?;
            outbox.send_file(Frame::Split(frame)).await.ok()?;
        }
        moved += read;
        let mut credit = download.credit.lock();
        credit.sent_bytes(read);
        if read < want {
            let sent = credit.sent();
            credit.truncate(sent);
        }
    }
    Some(TransferEnd::Done(TransferResult {
        bytes: moved,
        sha256: reading.hasher.map(|hasher| hex(&hasher.finalize())),
    }))
}

/// The buffers a download uses in turn: one is read into while the other is on its way.
const BUFFERS: usize = 2;

/// What reads a download, on the blocking pool: its file, and the digest of what was read.
struct Reading {
    source: Box<dyn DownloadSource>,
    hasher: Option<Sha256>,
    /// The chunks sent last. One that is written is read into again: a new buffer of a chunk's
    /// size costs a mapping, and a fault for each of its pages.
    sent: VecDeque<Bytes>,
}

impl Reading {
    fn new(source: Box<dyn DownloadSource>, digest: bool) -> Reading {
        Reading {
            source,
            hasher: digest.then(Sha256::new),
            sent: VecDeque::with_capacity(BUFFERS),
        }
    }

    fn buffer(&mut self) -> BytesMut {
        let written = self.sent.iter().position(Bytes::is_unique);
        written
            .and_then(|at| self.sent.remove(at))
            .and_then(|chunk| chunk.try_into_mut().ok())
            .unwrap_or_default()
    }

    /// Reads up to `want` bytes at `offset`; fewer at the file's end alone.
    fn chunk(&mut self, offset: u64, want: u64) -> std::io::Result<Bytes> {
        let mut buffer = self.buffer();
        buffer.resize(usize::try_from(want).unwrap_or(0), 0);
        let mut filled = 0;
        while filled < buffer.len() {
            let read = self
                .source
                .read_at(offset + filled as u64, &mut buffer[filled..]);
            match read {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        buffer.truncate(filled);
        if let Some(hasher) = &mut self.hasher {
            hasher.update(&buffer);
        }
        let chunk = buffer.freeze();
        if self.sent.len() < BUFFERS {
            self.sent.push_back(chunk.clone());
        }
        Ok(chunk)
    }
}

#[cfg(test)]
#[path = "transfer.test.rs"]
mod tests;
