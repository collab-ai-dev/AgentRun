//! A connection's writer: one task owns the write side and serves four bounded lanes in order.
//!
//! | Lane | Carries | Rule |
//! |---|---|---|
//! | Control | What the reader answers itself | The reader never waits: a full lane drops the connection |
//! | Credit | Uploads' grants | At most one mark per upload; the frame carries its latest credit |
//! | Data | Answers, process output, exits | Slots and a byte budget a producer waits for |
//! | File | Downloads' bytes and ends | Slots and a byte budget of their own |
//!
//! The writer sends a keepalive after a silence once the handshake is done.

use std::io::IoSlice;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use std::time::Duration;

use agentrun_guest_wire::{GuestFrame, StreamFrame};
use parking_lot::Mutex;
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc, watch};
use tokio::time::{Instant, sleep_until};

use crate::frames::{encode_guest, file_credit};

/// One frame to write.
#[derive(Debug)]
pub(crate) enum Frame {
    /// A frame in one buffer.
    Whole(Vec<u8>),
    /// An output frame around its borrowed bytes.
    Split(StreamFrame),
}

impl Frame {
    fn len(&self) -> usize {
        match self {
            Frame::Whole(bytes) => bytes.len(),
            Frame::Split(split) => split.len(),
        }
    }
}

/// A frame and the lane's byte budget it holds until it is written.
#[derive(Debug)]
pub(crate) struct Queued {
    frame: Frame,
    _bytes: OwnedSemaphorePermit,
}

/// The writer is gone: the connection ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Closed;

/// A lane with slots and a byte budget.
#[derive(Clone, Debug)]
struct Lane {
    tx: mpsc::Sender<Queued>,
    bytes: Arc<Semaphore>,
    capacity: usize,
}

impl Lane {
    async fn send(&self, frame: Frame) -> Result<(), Closed> {
        let want = frame.len().clamp(1, self.capacity);
        let want = u32::try_from(want).unwrap_or(u32::MAX);
        let slot = self.tx.reserve().await.map_err(|_| Closed)?;
        let bytes = Arc::clone(&self.bytes)
            .acquire_many_owned(want)
            .await
            .map_err(|_| Closed)?;
        slot.send(Queued {
            frame,
            _bytes: bytes,
        });
        Ok(())
    }
}

/// Upload credit marks not yet written, in the order they were made: one per upload, holding
/// the upload's latest credit.
#[derive(Debug, Default)]
struct Marks {
    pending: Vec<(u64, Arc<AtomicU64>)>,
}

/// The producers' side of a connection's writer: the data, file and credit lanes.
#[derive(Clone, Debug)]
pub(crate) struct Outbox {
    data: Lane,
    file: Lane,
    marks: Arc<Mutex<Marks>>,
    marked: Arc<Notify>,
    closed: watch::Receiver<bool>,
}

impl Outbox {
    /// Queues a frame on the data lane, waiting for a slot and room.
    pub(crate) async fn send_data(&self, frame: Frame) -> Result<(), Closed> {
        self.data.send(frame).await
    }

    /// Queues a control frame on the data lane.
    pub(crate) async fn send_control(&self, frame: &GuestFrame) -> Result<(), Closed> {
        let bytes = encode_guest(frame).map_err(|_| Closed)?;
        self.data.send(Frame::Whole(bytes)).await
    }

    /// Queues a frame on the file lane.
    pub(crate) async fn send_file(&self, frame: Frame) -> Result<(), Closed> {
        self.file.send(frame).await
    }

    /// Marks an upload's credit for writing; a mark already pending carries the latest credit.
    pub(crate) fn mark_credit(&self, transfer_id: u64, credit: &Arc<AtomicU64>) {
        let mut marks = self.marks.lock();
        if !marks.pending.iter().any(|(id, _)| *id == transfer_id) {
            marks.pending.push((transfer_id, Arc::clone(credit)));
        }
        drop(marks);
        self.marked.notify_one();
    }

    /// Whether the writer ended.
    #[cfg(test)]
    pub(crate) fn is_closed(&self) -> bool {
        *self.closed.borrow()
    }

    /// Resolves once the writer ended: the connection is gone.
    pub(crate) async fn closed(&self) {
        let mut closed = self.closed.clone();
        let _ = closed.wait_for(|closed| *closed).await;
    }
}

/// The reader's side: the control lane, which never waits.
#[derive(Debug)]
pub(crate) struct ControlLane {
    tx: mpsc::Sender<Vec<u8>>,
}

impl ControlLane {
    /// Queues a frame; a full lane means the peer stopped reading.
    pub(crate) fn send(&self, frame: &GuestFrame) -> Result<(), crate::error::Error> {
        let bytes = encode_guest(frame)?;
        self.tx
            .try_send(bytes)
            .map_err(|_| crate::error::ControlLaneFullSnafu.build())
    }
}

/// What the writer task takes.
pub(crate) struct WriterParts {
    control: mpsc::Receiver<Vec<u8>>,
    data: mpsc::Receiver<Queued>,
    file: mpsc::Receiver<Queued>,
    marks: Arc<Mutex<Marks>>,
    marked: Arc<Notify>,
    closed: watch::Sender<bool>,
}

/// The sizes of a connection's lanes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LaneSizes {
    pub(crate) control_frames: usize,
    pub(crate) data_slots: usize,
    pub(crate) data_bytes: usize,
    pub(crate) file_slots: usize,
    pub(crate) file_bytes: usize,
}

/// A connection's lanes and its writer's parts.
pub(crate) fn lanes(sizes: LaneSizes) -> (ControlLane, Outbox, WriterParts) {
    let (control_tx, control_rx) = mpsc::channel(sizes.control_frames.max(1));
    let (data_tx, data_rx) = mpsc::channel(sizes.data_slots.max(1));
    let (file_tx, file_rx) = mpsc::channel(sizes.file_slots.max(1));
    let marks = Arc::new(Mutex::new(Marks::default()));
    let marked = Arc::new(Notify::new());
    let (closed, closed_rx) = watch::channel(false);
    let lane = |tx, bytes: usize| Lane {
        tx,
        bytes: Arc::new(Semaphore::new(bytes.max(1))),
        capacity: bytes.max(1),
    };
    (
        ControlLane { tx: control_tx },
        Outbox {
            data: lane(data_tx, sizes.data_bytes),
            file: lane(file_tx, sizes.file_bytes),
            marks: Arc::clone(&marks),
            marked: Arc::clone(&marked),
            closed: closed_rx,
        },
        WriterParts {
            control: control_rx,
            data: data_rx,
            file: file_rx,
            marks,
            marked,
            closed,
        },
    )
}

/// Writes one frame, the parts of a split frame in one vectored write.
async fn write_frame<W: AsyncWrite + Unpin>(writer: &mut W, frame: &Frame) -> std::io::Result<()> {
    match frame {
        Frame::Whole(bytes) => writer.write_all(bytes).await,
        Frame::Split(split) => {
            let [head, data, tail] = split.parts();
            let mut slices = [IoSlice::new(head), IoSlice::new(data), IoSlice::new(tail)];
            let mut rest: &mut [IoSlice<'_>] = &mut slices;
            IoSlice::advance_slices(&mut rest, 0);
            while !rest.is_empty() {
                let written = writer.write_vectored(rest).await?;
                if written == 0 {
                    return Err(std::io::ErrorKind::WriteZero.into());
                }
                IoSlice::advance_slices(&mut rest, written);
            }
            Ok(())
        }
    }
}

/// Runs a connection's writer until the reader closes the control lane (after writing what it
/// queued there) or a write fails. Keepalives start once `keepalive` is set.
pub(crate) async fn run<W: AsyncWrite + Unpin>(
    mut writer: W,
    mut parts: WriterParts,
    keepalive: Arc<AtomicBool>,
    keepalive_after: Duration,
) -> std::io::Result<()> {
    let keepalive_frame = encode_guest(&GuestFrame::Keepalive(Default::default()))
        .map_err(|_| std::io::Error::other("cannot encode a keepalive"))?;
    let mut deadline = Instant::now() + keepalive_after;
    let result = loop {
        let written = tokio::select! {
            biased;
            control = parts.control.recv() => match control {
                Some(bytes) => writer.write_all(&bytes).await,
                None => break Ok(()),
            },
            () = parts.marked.notified() => {
                let pending = std::mem::take(&mut parts.marks.lock().pending);
                let mut result = Ok(());
                for (transfer_id, credit) in pending {
                    let Ok(frame) = file_credit(transfer_id, credit.load(Ordering::Acquire)) else {
                        continue;
                    };
                    result = writer.write_all(&frame).await;
                    if result.is_err() {
                        break;
                    }
                }
                result
            }
            Some(queued) = parts.data.recv() => write_frame(&mut writer, &queued.frame).await,
            Some(queued) = parts.file.recv() => write_frame(&mut writer, &queued.frame).await,
            () = sleep_until(deadline), if keepalive.load(Ordering::Acquire) => {
                writer.write_all(&keepalive_frame).await
            }
        };
        if let Err(error) = written {
            break Err(error);
        }
        deadline = Instant::now() + keepalive_after;
    };
    parts.closed.send_replace(true);
    // Dropping the receivers fails every producer still waiting.
    drop(parts);
    let _ = writer.shutdown().await;
    result
}

#[cfg(test)]
#[path = "writer.test.rs"]
mod tests;
