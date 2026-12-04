//! File transfers as raw frames under credit.
//!
//! An upload belongs to the sandbox under its open's idempotency key: the reader applies its
//! bytes in frame order and never waits for a disk; one blocking job at a time writes its queue
//! and grants credit as it writes, so a frozen or slow filesystem stalls that upload alone. A
//! download belongs to its connection: it reads one chunk at a time, only as far as the host's
//! credit allows, and ends behind its last bytes. No transfer calls `fsync`.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_agent_state::{ByteBudget, CreditError, DownloadCredit, UploadCredit};
use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    GuestFrame, TransferEndedFrame, TransferFailedFrame, TransferResult,
};
use bytes::Bytes;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use crate::error::{internal, invalid};
use crate::frames::file_output;
use crate::platform::{DownloadSource, UploadSink};
use crate::writer::{Frame, Outbox};

/// A download reads this much at a time.
pub(crate) const DOWNLOAD_CHUNK: u64 = 256 * 1024;
/// Upload frames below this are gathered into one buffer before a write.
const GATHER_BELOW: usize = 16 * 1024;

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

/// How an upload ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum UploadEnd {
    /// Its last byte was written and committed.
    Done(TransferResult),
    /// It failed; nothing is remembered.
    Failed(AgentError),
}

/// An upload: its credit, its queue, its file and the connection it is attached to.
pub(crate) struct Upload {
    pub(crate) transfer_id: u64,
    pub(crate) key: String,
    state: Mutex<UploadState>,
    credit_mark: Arc<AtomicU64>,
}

impl std::fmt::Debug for Upload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upload")
            .field("transfer_id", &self.transfer_id)
            .field("key", &self.key)
            .finish()
    }
}

struct UploadState {
    credit: UploadCredit,
    queue: VecDeque<(u64, Bytes)>,
    eof: bool,
    sink: Option<Box<dyn UploadSink>>,
    hasher: Option<Sha256>,
    job_running: bool,
    ended: bool,
    attached: Option<(u64, Outbox)>,
}

/// What the reader does after a file frame.
pub(crate) enum InputStep {
    /// Nothing more.
    Queued,
    /// Start the upload's writer job.
    StartJob,
    /// The frame broke the upload.
    Broken(AgentError),
}

impl Upload {
    pub(crate) fn new(
        transfer_id: u64,
        key: &str,
        sink: Box<dyn UploadSink>,
        window: u64,
        digest: bool,
    ) -> Upload {
        Upload {
            transfer_id,
            key: key.to_string(),
            state: Mutex::new(UploadState {
                credit: UploadCredit::new(0, window),
                queue: VecDeque::new(),
                eof: false,
                sink: Some(sink),
                hasher: digest.then(Sha256::new),
                job_running: false,
                ended: false,
                attached: None,
            }),
            credit_mark: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Attaches the upload to a connection; answers the offset of the next byte it takes and
    /// its credit.
    pub(crate) fn attach(
        &self,
        connection: u64,
        outbox: Outbox,
        budget: &ByteBudget,
    ) -> (u64, u64) {
        let mut state = self.state.lock();
        state.credit.grant(budget);
        state.attached = Some((connection, outbox));
        let granted = state.credit.granted();
        self.credit_mark.store(granted, Ordering::Release);
        (state.credit.received(), granted)
    }

    /// Detaches the upload from `connection`, if it is attached there.
    pub(crate) fn detach(&self, connection: u64) -> bool {
        let mut state = self.state.lock();
        if state
            .attached
            .as_ref()
            .is_some_and(|(id, _)| *id == connection)
        {
            state.attached = None;
            return true;
        }
        false
    }

    /// Whether the upload is attached to `connection`.
    pub(crate) fn attached_to(&self, connection: u64) -> bool {
        self.state
            .lock()
            .attached
            .as_ref()
            .is_some_and(|(id, _)| *id == connection)
    }

    /// Takes a frame of bytes at `offset` (the reader's step, which never waits).
    pub(crate) fn receive(&self, offset: u64, data: Bytes, eof: bool) -> InputStep {
        let mut state = self.state.lock();
        if state.ended {
            return InputStep::Broken(invalid("the upload ended"));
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
            state
                .queue
                .push_back((offset + skip as u64, data.slice(skip..)));
        }
        if eof && offset + data.len() as u64 >= state.credit.received() {
            state.eof = true;
        }
        if !state.job_running && (!state.queue.is_empty() || state.eof) {
            state.job_running = true;
            InputStep::StartJob
        } else {
            InputStep::Queued
        }
    }

    /// Marks the upload ended and takes its file back, giving its credit back.
    pub(crate) fn end(&self, budget: &ByteBudget) -> Option<Box<dyn UploadSink>> {
        let mut state = self.state.lock();
        state.ended = true;
        state.queue.clear();
        state.credit.release(budget);
        state.sink.take()
    }

    fn outbox(&self) -> Option<Outbox> {
        self.state
            .lock()
            .attached
            .as_ref()
            .map(|(_, outbox)| outbox.clone())
    }

    /// Tries to raise the upload's credit; marks the credit lane where it rose.
    pub(crate) fn regrant(&self, budget: &ByteBudget) {
        let mut state = self.state.lock();
        if state.ended {
            return;
        }
        if state.credit.grant(budget) {
            self.credit_mark
                .store(state.credit.granted(), Ordering::Release);
            if let Some((_, outbox)) = &state.attached {
                outbox.mark_credit(self.transfer_id, &self.credit_mark);
            }
        }
    }

    /// Whether the upload waits for budget: no bytes to write and no credit beyond them.
    pub(crate) fn starved(&self) -> bool {
        let state = self.state.lock();
        !state.ended && state.credit.granted() <= state.credit.received()
    }
}

/// Runs an upload's writer job: writes its queue in batches on the blocking pool, grants credit
/// as it writes, and commits after the last byte. Answers how the upload ended, or `None` while
/// it waits for more bytes.
pub(crate) async fn write_job(upload: Arc<Upload>, budget: Arc<ByteBudget>) -> Option<UploadEnd> {
    loop {
        let (batch, sink, hasher, eof) = {
            let mut state = upload.state.lock();
            if state.ended {
                state.job_running = false;
                return None;
            }
            let mut batch: Vec<(u64, Bytes)> = Vec::new();
            while let Some((offset, data)) = state.queue.pop_front() {
                match batch.last_mut() {
                    Some((last_offset, last))
                        if last.len() < GATHER_BELOW
                            && data.len() < GATHER_BELOW
                            && *last_offset + last.len() as u64 == offset =>
                    {
                        let mut gathered = Vec::with_capacity(last.len() + data.len());
                        gathered.extend_from_slice(last);
                        gathered.extend_from_slice(&data);
                        *last = Bytes::from(gathered);
                    }
                    _ => batch.push((offset, data)),
                }
            }
            if batch.is_empty() && !state.eof {
                state.job_running = false;
                return None;
            }
            let eof = state.eof && batch.is_empty();
            let Some(sink) = state.sink.take() else {
                state.job_running = false;
                return None;
            };
            (batch, sink, state.hasher.take(), eof)
        };
        if eof {
            return Some(commit(&upload, sink, hasher, &budget).await);
        }
        let written: u64 = batch.iter().map(|(_, data)| data.len() as u64).sum();
        let outcome = tokio::task::spawn_blocking(move || {
            let mut sink = sink;
            let mut hasher = hasher;
            for (offset, data) in &batch {
                if let Err(error) = sink.write_at(*offset, data) {
                    return (sink, hasher, Err(error));
                }
                if let Some(hasher) = &mut hasher {
                    hasher.update(data);
                }
            }
            (sink, hasher, Ok(()))
        })
        .await;
        let (sink, hasher, result) = match outcome {
            Ok(outcome) => outcome,
            Err(_) => {
                return Some(fail(
                    &upload,
                    None,
                    internal("the upload's writer stopped"),
                    &budget,
                ));
            }
        };
        if let Err(error) = result {
            return Some(fail(
                &upload,
                Some(sink),
                internal(format!("cannot write the upload: {error}")),
                &budget,
            ));
        }
        let mut state = upload.state.lock();
        state.sink = Some(sink);
        state.hasher = hasher;
        state.credit.wrote(written, &budget);
        if state.credit.grant(&budget) {
            upload
                .credit_mark
                .store(state.credit.granted(), Ordering::Release);
            if let Some((_, outbox)) = &state.attached {
                outbox.mark_credit(upload.transfer_id, &upload.credit_mark);
            }
        }
    }
}

async fn commit(
    upload: &Arc<Upload>,
    sink: Box<dyn UploadSink>,
    hasher: Option<Sha256>,
    budget: &ByteBudget,
) -> UploadEnd {
    let committed = tokio::task::spawn_blocking(move || sink.commit()).await;
    match committed {
        Ok(Ok(())) => {
            let bytes = {
                let mut state = upload.state.lock();
                let bytes = state.credit.received();
                state.ended = true;
                state.job_running = false;
                state.credit.release(budget);
                bytes
            };
            let result = TransferResult {
                bytes,
                sha256: hasher.map(|hasher| hex(&hasher.finalize())),
            };
            if let Some(outbox) = upload.outbox() {
                let _ = outbox
                    .send_control(&GuestFrame::TransferEnded(TransferEndedFrame {
                        transfer_id: upload.transfer_id,
                        result: result.clone(),
                    }))
                    .await;
            }
            UploadEnd::Done(result)
        }
        Ok(Err(error)) => fail(
            upload,
            None,
            internal(format!("cannot commit the upload: {error}")),
            budget,
        ),
        Err(_) => fail(
            upload,
            None,
            internal("the upload's writer stopped"),
            budget,
        ),
    }
}

fn fail(
    upload: &Arc<Upload>,
    sink: Option<Box<dyn UploadSink>>,
    error: AgentError,
    budget: &ByteBudget,
) -> UploadEnd {
    let leftover = upload.end(budget);
    upload.state.lock().job_running = false;
    for sink in [sink, leftover].into_iter().flatten() {
        tokio::task::spawn_blocking(move || sink.abort());
    }
    if let Some(outbox) = upload.outbox() {
        let frame = GuestFrame::TransferFailed(TransferFailedFrame {
            transfer_id: upload.transfer_id,
            error: error.clone(),
        });
        tokio::spawn(async move {
            let _ = outbox.send_control(&frame).await;
        });
    }
    UploadEnd::Failed(error)
}

/// A download: the host's credit for it, which the reader raises.
#[derive(Debug)]
pub(crate) struct Download {
    pub(crate) transfer_id: u64,
    credit: Mutex<DownloadCredit>,
    changed: watch::Sender<u64>,
}

impl Download {
    pub(crate) fn new(transfer_id: u64, offset: u64, end: u64, window: u64) -> Download {
        Download {
            transfer_id,
            credit: Mutex::new(DownloadCredit::new(offset, end, window)),
            changed: watch::channel(0).0,
        }
    }

    /// The host raised its credit.
    pub(crate) fn grant(&self, up_to: u64) {
        self.credit.lock().grant(up_to);
        self.changed
            .send_modify(|version| *version = version.wrapping_add(1));
    }
}

/// Sends a download's bytes within the host's credit, then its end behind the last bytes.
pub(crate) async fn send_download(
    download: Arc<Download>,
    source: Box<dyn DownloadSource>,
    digest: bool,
    outbox: Outbox,
) {
    let mut changes = download.changed.subscribe();
    let mut source = Some(source);
    let mut hasher = digest.then(Sha256::new);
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
        if done {
            break;
        }
        if want == 0 {
            let changed = tokio::select! {
                changed = changes.changed() => changed.is_ok(),
                () = outbox.closed() => false,
            };
            if !changed {
                return;
            }
            continue;
        }
        let Some(reader) = source.take() else {
            return;
        };
        let read = tokio::task::spawn_blocking(move || {
            let mut reader = reader;
            let mut buffer = vec![0u8; want as usize];
            let mut filled = 0;
            let result = loop {
                if filled == buffer.len() {
                    break Ok(filled);
                }
                match reader.read_at(offset + filled as u64, &mut buffer[filled..]) {
                    Ok(0) => break Ok(filled),
                    Ok(n) => filled += n,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(error) => break Err(error),
                }
            };
            buffer.truncate(filled);
            (reader, buffer, result)
        })
        .await;
        let Ok((reader, buffer, result)) = read else {
            return;
        };
        source = Some(reader);
        let read = match result {
            Ok(read) => read,
            Err(error) => {
                let _ = outbox
                    .send_file(failed_frame(
                        download.transfer_id,
                        internal(format!("cannot read the file: {error}")),
                    ))
                    .await;
                return;
            }
        };
        if read == 0 {
            download.credit.lock().truncate(offset);
            break;
        }
        let data = Bytes::from(buffer);
        if let Some(hasher) = &mut hasher {
            hasher.update(&data);
        }
        let Ok(frame) = file_output(download.transfer_id, offset, data) else {
            return;
        };
        if outbox.send_file(Frame::Split(frame)).await.is_err() {
            return;
        }
        moved += read as u64;
        let mut credit = download.credit.lock();
        credit.sent_bytes(read as u64);
        if (read as u64) < want {
            let sent = credit.sent();
            credit.truncate(sent);
        }
    }
    let ended = GuestFrame::TransferEnded(TransferEndedFrame {
        transfer_id: download.transfer_id,
        result: TransferResult {
            bytes: moved,
            sha256: hasher.map(|hasher| hex(&hasher.finalize())),
        },
    });
    if let Ok(bytes) = crate::frames::encode_guest(&ended) {
        let _ = outbox.send_file(Frame::Whole(bytes)).await;
    }
}

fn failed_frame(transfer_id: u64, error: AgentError) -> Frame {
    let frame = GuestFrame::TransferFailed(TransferFailedFrame { transfer_id, error });
    Frame::Whole(crate::frames::encode_guest(&frame).unwrap_or_default())
}

#[cfg(test)]
#[path = "transfer.test.rs"]
mod tests;
