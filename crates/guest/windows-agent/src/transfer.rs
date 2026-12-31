//! File transfers under credit.
//!
//! **Uploads** belong to the sandbox under their idempotency key, not to a connection: an open
//! with the key of an upload that has not ended takes it over from the offset the service holds,
//! and an open with the key of one that ended answers its result. The service grants credit a
//! window ahead of what it wrote, in steps of a quarter window; a frame past the credit, a gap
//! or a frame after the end fails the upload. A writer thread writes the queued bytes by offset
//! and, at the end, commits the file (an atomic upload moves its file over the target). Whoever
//! ends an upload first decides: one ended by a failure or a clone never commits, and one that
//! commits is waited for. A connection hears of an upload only after the answer that named it, and
//! of its end only after the ledger holds it. The ledger keeps open uploads, each with its place
//! among the open transfers, and the results of ended ones; a new upload forgets the oldest ended
//! one past `MAX_RECORDS`.
//!
//! **Downloads** belong to their connection and end with it: the bytes go within the credit the
//! host grants, a window from the start before its first grant. A file that ends before the bytes
//! its size promised fails the download; one whose size reads zero, as a device's does, is read
//! to its end.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    GuestFrame, TransferEndedFrame, TransferFailedFrame, TransferResult,
};
use bytes::Bytes;
use parking_lot::{Condvar, Mutex};
use sha2::{Digest, Sha256};

use crate::frames;
use crate::outbox::Outbox;
use crate::platform::{DownloadSource, UploadSink};
use crate::refusal::{conflict, invalid};
use crate::slots::Slot;

/// The lowercase hex of a digest.
pub fn hex(digest: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

/// A transfer's failure frame.
pub fn failed(transfer_id: u64, error: AgentError) -> GuestFrame {
    GuestFrame::TransferFailed(TransferFailedFrame { transfer_id, error })
}

/// The connection an upload answers on.
#[derive(Clone, Debug)]
struct Owner {
    connection: u64,
    outbox: Arc<Outbox>,
    /// The credit it was told; `None` until the answer that names the upload went ahead.
    told: Option<u64>,
}

#[derive(Default)]
struct UploadState {
    owner: Option<Owner>,
    detached_at: Option<Instant>,
    received: u64,
    written: u64,
    credit: u64,
    queue: VecDeque<(u64, Bytes)>,
    eof: bool,
    writing: bool,
    /// The writer moves the file over its target: too late for another end.
    committing: bool,
    ended: bool,
    /// How it ended, until its connection was told.
    outcome: Option<GuestFrame>,
    sink: Option<Box<dyn UploadSink>>,
    digest: Option<Sha256>,
}

/// What a frame of an upload's bytes did.
#[derive(Debug, PartialEq, Eq)]
pub enum UploadStep {
    /// The bytes are queued for the writer, which runs.
    Queued,
    /// The bytes are queued: start the writer.
    StartWriter,
    /// The upload failed: answer and forget it.
    Broken(AgentError),
}

/// How an upload's writer ended.
#[derive(Debug, PartialEq)]
pub enum UploadEnd {
    /// The queue is empty and more bytes will come.
    Idle,
    /// The upload committed.
    Done(TransferResult),
    /// The upload failed.
    Failed(AgentError),
    /// [`Upload::end`] ended it meanwhile, and nothing was committed.
    Ended,
}

/// One upload.
pub struct Upload {
    /// Its transfer ID.
    pub transfer_id: u64,
    /// The idempotency key it belongs to.
    pub key: String,
    window: u64,
    step: u64,
    state: Mutex<UploadState>,
    changed: Condvar,
}

impl std::fmt::Debug for Upload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upload")
            .field("transfer_id", &self.transfer_id)
            .field("key", &self.key)
            .finish()
    }
}

impl Upload {
    /// An upload into `sink`, granted `window` ahead in steps of `step`.
    pub fn new(
        transfer_id: u64,
        key: &str,
        sink: Box<dyn UploadSink>,
        window: u64,
        step: u64,
        digest: bool,
    ) -> Upload {
        Upload {
            transfer_id,
            key: key.to_string(),
            window,
            step: step.max(1),
            state: Mutex::new(UploadState {
                credit: window,
                sink: Some(sink),
                digest: digest.then(Sha256::new),
                ..UploadState::default()
            }),
            changed: Condvar::new(),
        }
    }

    /// Belongs to `connection` from now: the offset the host sends from and its credit, for the
    /// answer that names the upload. Until [`Upload::announce`] says that the answer went ahead,
    /// nothing else is told. A connection that had it before hears that it lost it.
    pub fn attach(&self, connection: u64, outbox: Arc<Outbox>) -> (u64, u64) {
        let (before, opened) = {
            let mut state = self.state.lock();
            let owner = Owner {
                connection,
                outbox,
                told: None,
            };
            let before = state.owner.replace(owner);
            state.detached_at = None;
            (before, (state.received, state.credit))
        };
        if let Some(before) = before.filter(|before| before.connection != connection) {
            let gone = conflict("the upload was taken over by another connection");
            // One that does not read loses its connection, and with it the word.
            if let Some(frame) = frames::control(&failed(self.transfer_id, gone)) {
                let _ = before.outbox.control(frame, Duration::ZERO);
            }
        }
        opened
    }

    /// The answer that named the upload to `connection`, with `credit`, is queued: what happened
    /// since is told, and what happens from now.
    pub fn announce(&self, connection: u64, credit: u64) {
        {
            let mut state = self.state.lock();
            let owner = state.owner.as_mut();
            let Some(owner) = owner.filter(|owner| owner.connection == connection) else {
                return;
            };
            owner.told = Some(credit);
        }
        self.tell();
    }

    /// Tells the connection what it does not know: the upload's end, or a credit that rose by a
    /// step.
    pub fn tell(&self) {
        let (outbox, frame) = {
            let mut state = self.state.lock();
            let UploadState {
                owner,
                outcome,
                credit,
                eof,
                ended,
                ..
            } = &mut *state;
            let Some(owner) = owner else {
                return;
            };
            let Some(told) = owner.told else {
                return;
            };
            let frame = if let Some(outcome) = outcome.take() {
                frames::control(&outcome)
            } else if !*ended && !*eof && *credit >= told + self.step {
                owner.told = Some(*credit);
                frames::file_credit(self.transfer_id, *credit)
            } else {
                None
            };
            (Arc::clone(&owner.outbox), frame)
        };
        if let Some(frame) = frame {
            let _ = outbox.data(frame);
        }
    }

    /// `connection` ended: the upload waits for another.
    pub fn detach(&self, connection: u64) {
        let mut state = self.state.lock();
        if state
            .owner
            .as_ref()
            .is_some_and(|owner| owner.connection == connection)
        {
            state.owner = None;
            state.detached_at = Some(Instant::now());
        }
    }

    /// When the upload lost its connection, if it has none.
    pub fn detached_at(&self) -> Option<Instant> {
        self.state.lock().detached_at
    }

    /// Whether `connection` holds the upload.
    pub fn attached_to(&self, connection: u64) -> bool {
        self.state
            .lock()
            .owner
            .as_ref()
            .is_some_and(|owner| owner.connection == connection)
    }

    /// Takes a frame of bytes at `offset`. Applied by the reader; never waits.
    pub fn receive(&self, offset: u64, data: Bytes, eof: bool) -> UploadStep {
        let mut state = self.state.lock();
        if state.ended || (state.eof && offset + data.len() as u64 > state.received) {
            return UploadStep::Broken(conflict("the upload already ended"));
        }
        if offset > state.received {
            return UploadStep::Broken(invalid(format!(
                "the bytes at {offset} leave a gap: the upload holds {}",
                state.received
            )));
        }
        let skip = (state.received - offset).min(data.len() as u64) as usize;
        let fresh = data.slice(skip..);
        let end = state.received + fresh.len() as u64;
        if end > state.credit {
            return UploadStep::Broken(invalid(format!(
                "the bytes reach {end}, past the credit of {}",
                state.credit
            )));
        }
        if !fresh.is_empty() {
            let at = state.received;
            state.queue.push_back((at, fresh));
            state.received = end;
        }
        if eof {
            state.eof = true;
        }
        if !state.writing && (!state.queue.is_empty() || state.eof) {
            state.writing = true;
            return UploadStep::StartWriter;
        }
        UploadStep::Queued
    }

    /// Writes the queued bytes until the queue is empty: the writer thread's work. Its caller
    /// [tells](Upload::tell) how it ended, once the ledger holds it.
    pub fn write(&self) -> UploadEnd {
        let mut sink = {
            let mut state = self.state.lock();
            match state.sink.take() {
                Some(sink) => sink,
                None => {
                    state.writing = false;
                    return UploadEnd::Ended;
                }
            }
        };
        loop {
            let next = {
                let mut state = self.state.lock();
                if state.ended {
                    state.writing = false;
                    drop(state);
                    sink.abort();
                    return UploadEnd::Ended;
                }
                match state.queue.pop_front() {
                    Some(chunk) => Some(chunk),
                    None if state.eof => {
                        state.committing = true;
                        None
                    }
                    None => {
                        state.sink = Some(sink);
                        state.writing = false;
                        return UploadEnd::Idle;
                    }
                }
            };
            let Some((offset, data)) = next else {
                return self.commit(sink);
            };
            if let Err(error) = sink.write_at(offset, &data) {
                sink.abort();
                return self.fail(crate::refusal::io("write the upload", &error));
            }
            {
                let mut state = self.state.lock();
                state.written = offset + data.len() as u64;
                if let Some(digest) = &mut state.digest {
                    digest.update(&data);
                }
                state.credit = state.written + self.window;
            }
            self.tell();
        }
    }

    fn commit(&self, sink: Box<dyn UploadSink>) -> UploadEnd {
        if let Err(error) = sink.commit() {
            return self.fail(crate::refusal::io("commit the upload", &error));
        }
        let result = {
            let mut state = self.state.lock();
            state.ended = true;
            state.writing = false;
            let result = TransferResult {
                bytes: state.written,
                sha256: state.digest.take().map(|digest| hex(&digest.finalize())),
            };
            state.outcome = Some(GuestFrame::TransferEnded(TransferEndedFrame {
                transfer_id: self.transfer_id,
                result: result.clone(),
            }));
            result
        };
        self.changed.notify_all();
        UploadEnd::Done(result)
    }

    fn fail(&self, error: AgentError) -> UploadEnd {
        {
            let mut state = self.state.lock();
            state.writing = false;
            if state.ended {
                return UploadEnd::Ended;
            }
            state.ended = true;
            state.queue.clear();
            state.outcome = Some(failed(self.transfer_id, error.clone()));
        }
        self.changed.notify_all();
        UploadEnd::Failed(error)
    }

    /// Ends the upload with `error`, which its connection is [told](Upload::tell).
    pub fn refuse(&self, error: AgentError) {
        if self.end() {
            self.state.lock().outcome = Some(failed(self.transfer_id, error));
        }
    }

    /// Ends the upload where it has not ended: its file is removed (an atomic upload's) and its
    /// writer commits nothing. One whose commit began ends with it, which is waited for. Answers
    /// whether this call ended it.
    pub fn end(&self) -> bool {
        let sink = {
            let mut state = self.state.lock();
            while state.committing && !state.ended {
                self.changed.wait(&mut state);
            }
            if state.ended {
                return false;
            }
            state.ended = true;
            state.queue.clear();
            state.sink.take()
        };
        if let Some(sink) = sink {
            sink.abort();
        }
        true
    }
}

/// What the ledger holds under a key.
#[derive(Debug)]
pub enum UploadLookup {
    /// An upload that has not ended.
    Open(Arc<Upload>),
    /// The result of one that ended.
    Ended(TransferResult),
    /// Nothing.
    Absent,
}

/// An upload that has not ended, with its place among the open transfers.
#[derive(Debug)]
struct OpenUpload {
    upload: Arc<Upload>,
    _place: Slot,
}

/// The sandbox's upload records.
#[derive(Debug)]
pub struct UploadLedger {
    open: HashMap<String, OpenUpload>,
    ended: HashMap<String, TransferResult>,
    ended_order: VecDeque<String>,
    max_records: usize,
}

impl UploadLedger {
    /// A ledger of at most `max_records` records.
    pub fn new(max_records: usize) -> UploadLedger {
        UploadLedger {
            open: HashMap::new(),
            ended: HashMap::new(),
            ended_order: VecDeque::new(),
            max_records: max_records.max(1),
        }
    }

    /// What the ledger holds under `key`.
    pub fn lookup(&self, key: &str) -> UploadLookup {
        if let Some(open) = self.open.get(key) {
            return UploadLookup::Open(Arc::clone(&open.upload));
        }
        match self.ended.get(key) {
            Some(result) => UploadLookup::Ended(result.clone()),
            None => UploadLookup::Absent,
        }
    }

    /// Holds a new upload and its `place`, forgetting the oldest ended ones past the bound.
    pub fn insert(&mut self, upload: Arc<Upload>, place: Slot) {
        while self.open.len() + self.ended.len() >= self.max_records {
            match self.ended_order.pop_front() {
                Some(key) => {
                    self.ended.remove(&key);
                }
                None => break,
            }
        }
        let open = OpenUpload {
            upload,
            _place: place,
        };
        self.open.insert(open.upload.key.clone(), open);
    }

    /// `upload` ended with `result`. Answers whether it was open.
    pub fn complete(&mut self, upload: &Arc<Upload>, result: TransferResult) -> bool {
        let was_open = self.remove(upload);
        if was_open {
            self.ended.insert(upload.key.clone(), result);
            self.ended_order.push_back(upload.key.clone());
        }
        was_open
    }

    /// Forgets `upload`, and not another that its key names since. Answers whether it was open.
    pub fn remove(&mut self, upload: &Arc<Upload>) -> bool {
        let open = self.open.get(&upload.key);
        let is_open = open.is_some_and(|open| Arc::ptr_eq(&open.upload, upload));
        if is_open {
            self.open.remove(&upload.key);
        }
        is_open
    }

    /// The open upload that has had no connection longest.
    pub fn longest_detached(&self) -> Option<Arc<Upload>> {
        self.open
            .values()
            .filter_map(|open| Some((open.upload.detached_at()?, &open.upload)))
            .min_by_key(|(at, _)| *at)
            .map(|(_, upload)| Arc::clone(upload))
    }

    /// Forgets every record, answering the open uploads: a clone starts a new upload namespace.
    pub fn clear(&mut self) -> Vec<Arc<Upload>> {
        self.ended.clear();
        self.ended_order.clear();
        self.open.drain().map(|(_, open)| open.upload).collect()
    }
}

/// The bytes of a file that a download carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadSpan {
    /// The first byte.
    pub offset: u64,
    /// The byte after the last.
    pub end: u64,
    /// Whether the file holds all of them by its size: a read that finds no more fails.
    pub is_sized: bool,
}

impl DownloadSpan {
    /// At most `length` bytes from `offset`, of a file of `size` bytes: to its end where no length
    /// is given. A size of zero may be a device's or a virtual file's, and says nothing.
    pub fn of(offset: u64, length: Option<u64>, size: u64) -> Result<DownloadSpan, AgentError> {
        let asked = length.map_or(u64::MAX, |length| offset.saturating_add(length));
        if size == 0 {
            return Ok(DownloadSpan {
                offset,
                end: asked,
                is_sized: false,
            });
        }
        if offset > size {
            return Err(invalid(format!(
                "the offset {offset} lies past the file's {size} bytes"
            )));
        }
        Ok(DownloadSpan {
            offset,
            end: asked.min(size),
            is_sized: true,
        })
    }
}

/// One download, on its connection.
#[derive(Debug)]
pub struct Download {
    /// Its transfer ID.
    pub transfer_id: u64,
    state: Mutex<(u64, bool)>,
    changed: Condvar,
}

impl Download {
    /// A download whose host granted bytes up to `credit` before its first grant.
    pub fn new(transfer_id: u64, credit: u64) -> Download {
        Download {
            transfer_id,
            state: Mutex::new((credit, false)),
            changed: Condvar::new(),
        }
    }

    /// The host grants bytes below `up_to`.
    pub fn grant(&self, up_to: u64) {
        let mut state = self.state.lock();
        state.0 = state.0.max(up_to);
        drop(state);
        self.changed.notify_all();
    }

    /// The connection ended.
    pub fn close(&self) {
        self.state.lock().1 = true;
        self.changed.notify_all();
    }

    /// Waits until bytes past `sent` are granted: the credit, or `None` once closed.
    fn credit_past(&self, sent: u64) -> Option<u64> {
        let mut state = self.state.lock();
        loop {
            if state.1 {
                return None;
            }
            if state.0 > sent {
                return Some(state.0);
            }
            self.changed.wait(&mut state);
        }
    }

    fn fail(&self, outbox: &Outbox, error: AgentError) {
        if let Some(frame) = frames::control(&failed(self.transfer_id, error)) {
            let _ = outbox.data(frame);
        }
    }

    /// Sends the bytes of `span` within credit, then the transfer's end.
    pub fn send(
        &self,
        source: &mut dyn DownloadSource,
        span: DownloadSpan,
        digest: bool,
        outbox: &Outbox,
        chunk: usize,
    ) {
        let DownloadSpan {
            offset,
            end,
            is_sized,
        } = span;
        let mut digest = digest.then(Sha256::new);
        let mut sent = offset;
        let mut buffer = vec![0u8; chunk.max(1)];
        while sent < end {
            let Some(credit) = self.credit_past(sent) else {
                return;
            };
            let want = (credit - sent).min(end - sent).min(buffer.len() as u64) as usize;
            let read = match source.read_at(sent, &mut buffer[..want]) {
                Ok(0) if is_sized => {
                    return self.fail(
                        outbox,
                        conflict(format!(
                            "the file shrank under the download: it ends at {sent} of {end}"
                        )),
                    );
                }
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    return self.fail(outbox, crate::refusal::io("read the file", &error));
                }
            };
            if let Some(digest) = &mut digest {
                digest.update(&buffer[..read]);
            }
            let data = Bytes::copy_from_slice(&buffer[..read]);
            let Some(frame) = frames::file_output(self.transfer_id, sent, data) else {
                return;
            };
            if outbox.data(frame).is_err() {
                return;
            }
            sent += read as u64;
        }
        let result = TransferResult {
            bytes: sent - offset,
            sha256: digest.map(|digest| hex(&digest.finalize())),
        };
        if let Some(frame) = frames::control(&GuestFrame::TransferEnded(TransferEndedFrame {
            transfer_id: self.transfer_id,
            result,
        })) {
            let _ = outbox.data(frame);
        }
    }
}

#[cfg(test)]
#[path = "transfer.test.rs"]
mod tests;
