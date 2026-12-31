//! A file's bytes on their way into the guest and out of it. A handle that is dropped before its
//! transfer ended gives it up, and the agent lets go of the file.

use std::collections::VecDeque;
use std::sync::Arc;

use agentrun_guest_wire::agent::v1::{FileInput, host_envelope};
use agentrun_guest_wire::operations::{EndTransferFrame, HostFrame, TransferResult};
use agentrun_guest_wire::{AgentError, StreamFrame};
use bytes::Bytes;
use parking_lot::Mutex;
use snafu::ResultExt;
use tokio::sync::Notify;

use crate::error::{ClosedSnafu, Error, RefusedSnafu, UnexpectedSnafu, WireSnafu};
use crate::lanes::{Bulk, CreditOf};
use crate::routes::Inner;

/// How a transfer ended.
#[derive(Clone, Debug)]
pub(crate) enum TransferEnd {
    Done(TransferResult),
    Failed(AgentError),
    /// The connection ended first.
    Closed(String),
}

impl TransferEnd {
    fn result(self) -> Result<TransferResult, Error> {
        match self {
            TransferEnd::Done(result) => Ok(result),
            TransferEnd::Failed(refusal) => RefusedSnafu { refusal }.fail(),
            TransferEnd::Closed(reason) => ClosedSnafu { reason }.fail(),
        }
    }
}

/// What the task that reads keeps for an upload.
#[derive(Debug)]
pub(crate) struct UploadState {
    /// The offset that bytes may be sent up to, and how the upload ended.
    state: Mutex<(u64, Option<TransferEnd>)>,
    changed: Notify,
}

impl UploadState {
    pub(crate) fn new(credit: u64) -> Arc<UploadState> {
        Arc::new(UploadState {
            state: Mutex::new((credit, None)),
            changed: Notify::new(),
        })
    }

    pub(crate) fn grant(&self, up_to: u64) {
        let mut state = self.state.lock();
        state.0 = state.0.max(up_to);
        drop(state);
        self.changed.notify_one();
    }

    pub(crate) fn end(&self, end: TransferEnd) {
        self.state.lock().1.get_or_insert(end);
        self.changed.notify_one();
    }
}

/// An upload: its bytes go as far as the agent granted, which it raises as it writes them.
pub struct Upload {
    inner: Arc<Inner>,
    transfer_id: u64,
    offset: u64,
    /// Its last byte was sent.
    whole: bool,
    state: Arc<UploadState>,
}

impl std::fmt::Debug for Upload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upload")
            .field("transfer_id", &self.transfer_id)
            .field("offset", &self.offset)
            .finish_non_exhaustive()
    }
}

impl Upload {
    pub(crate) fn new(
        inner: Arc<Inner>,
        transfer_id: u64,
        offset: u64,
        state: Arc<UploadState>,
    ) -> Upload {
        Upload {
            inner,
            transfer_id,
            offset,
            whole: false,
            state,
        }
    }

    /// The transfer's ID.
    pub fn transfer_id(&self) -> u64 {
        self.transfer_id
    }

    /// The offset of the next byte to send: where the agent's copy ended as it opened the upload,
    /// and what was sent since.
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// Waits until the agent has room, and answers for how many bytes; an upload that ended is its
    /// error.
    pub async fn room(&self) -> Result<usize, Error> {
        loop {
            {
                let state = self.state.state.lock();
                if let Some(end) = state.1.clone() {
                    drop(state);
                    end.result()?;
                    return UnexpectedSnafu {
                        what: "the end of an upload before its last byte",
                    }
                    .fail();
                }
                let room = state.0.saturating_sub(self.offset);
                if room > 0 {
                    return Ok(usize::try_from(room).unwrap_or(usize::MAX));
                }
            }
            self.state.changed.notified().await;
        }
    }

    /// Sends `data` as the agent has room for it; with `eof`, the file ends after it.
    pub async fn send(&mut self, mut data: Bytes, eof: bool) -> Result<(), Error> {
        if data.is_empty() && !eof {
            return Ok(());
        }
        loop {
            let room = match data.is_empty() {
                true => 0,
                false => self.room().await?,
            };
            let place = self.inner.outbox.bulk().await?;
            let most = self.inner.config.chunk_bytes.max(1);
            let take = data.len().min(most).min(room);
            let piece = data.split_to(take);
            let last = data.is_empty();
            let frame = StreamFrame::host(host_envelope::Payload::FileInput(FileInput {
                transfer_id: self.transfer_id,
                data: piece,
                eof: eof && last,
                offset: self.offset,
            }))
            .context(WireSnafu)?;
            place.send(Bulk::Stream(frame));
            self.offset += take as u64;
            self.whole |= eof && last;
            if last {
                return Ok(());
            }
        }
    }

    /// Waits for the upload's end: its result, or the agent's refusal.
    pub async fn finish(self) -> Result<TransferResult, Error> {
        loop {
            let end = self.state.state.lock().1.clone();
            if let Some(end) = end {
                return end.result();
            }
            self.state.changed.notified().await;
        }
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        let open = self.state.state.lock().1.is_none();
        if open && !self.whole {
            give_up(&self.inner, self.transfer_id);
        }
    }
}

/// Tells the agent that nobody goes on with a transfer.
pub(crate) fn give_up(inner: &Inner, transfer_id: u64) {
    inner.forget_transfer(transfer_id);
    (inner.outbox).note(HostFrame::EndTransfer(EndTransferFrame { transfer_id }));
}

/// One event of a download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadEvent {
    /// The bytes that follow those before.
    Data { offset: u64, data: Bytes },
    /// Every byte came.
    Ended(TransferResult),
}

/// What the task that reads keeps for a download.
#[derive(Debug)]
pub(crate) struct DownloadState {
    state: Mutex<Coming>,
    changed: Notify,
}

#[derive(Debug)]
struct Coming {
    chunks: VecDeque<Bytes>,
    /// The offset after the last byte that came.
    received: u64,
    granted: u64,
    end: Option<TransferEnd>,
}

impl DownloadState {
    pub(crate) fn new(offset: u64, window: u64) -> Arc<DownloadState> {
        Arc::new(DownloadState {
            state: Mutex::new(Coming {
                chunks: VecDeque::new(),
                received: offset,
                granted: offset.saturating_add(window),
                end: None,
            }),
            changed: Notify::new(),
        })
    }

    /// Takes bytes from the agent.
    pub(crate) fn receive(&self, offset: u64, data: Bytes) -> Result<(), &'static str> {
        let mut state = self.state.lock();
        if offset != state.received {
            return Err("a download's bytes out of their order");
        }
        let received = offset.saturating_add(data.len() as u64);
        if received > state.granted {
            return Err("a download's bytes past its credit");
        }
        state.received = received;
        state.chunks.push_back(data);
        drop(state);
        self.changed.notify_one();
        Ok(())
    }

    pub(crate) fn end(&self, end: TransferEnd) {
        self.state.lock().end.get_or_insert(end);
        self.changed.notify_one();
    }
}

/// A download: its bytes come as far as the client granted, which this handle raises as it hands
/// them over.
pub struct Download {
    inner: Arc<Inner>,
    transfer_id: u64,
    /// The offset after the last byte that was handed over.
    offset: u64,
    size: u64,
    window: u64,
    state: Arc<DownloadState>,
}

impl std::fmt::Debug for Download {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Download")
            .field("transfer_id", &self.transfer_id)
            .field("offset", &self.offset)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl Download {
    pub(crate) fn new(
        inner: Arc<Inner>,
        opened: &agentrun_guest_wire::operations::DownloadOpened,
        window: u64,
        state: Arc<DownloadState>,
    ) -> Download {
        Download {
            inner,
            transfer_id: opened.transfer_id,
            offset: opened.offset,
            size: opened.size,
            window,
            state,
        }
    }

    /// The transfer's ID.
    pub fn transfer_id(&self) -> u64 {
        self.transfer_id
    }

    /// The file's size as it was opened.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The offset of the next byte.
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// The next bytes, or the end once every byte came. A download that failed is its error. A
    /// caller that stops waiting for it loses nothing.
    pub async fn next(&mut self) -> Result<DownloadEvent, Error> {
        loop {
            {
                let mut state = self.state.state.lock();
                if let Some(data) = state.chunks.pop_front() {
                    let offset = self.offset;
                    self.offset += data.len() as u64;
                    if state.granted.saturating_sub(self.offset) <= self.window / 2 {
                        state.granted = self.offset.saturating_add(self.window);
                        let of = CreditOf::Download(self.transfer_id);
                        self.inner.outbox.credit(of, state.granted);
                    }
                    return Ok(DownloadEvent::Data { offset, data });
                }
                if let Some(end) = state.end.clone() {
                    drop(state);
                    return end.result().map(DownloadEvent::Ended);
                }
            }
            self.state.changed.notified().await;
        }
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        let open = self.state.state.lock().end.is_none();
        if open {
            give_up(&self.inner, self.transfer_id);
        }
    }
}
