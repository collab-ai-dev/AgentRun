//! A connection's writer: one task owns the write side and serves four bounded lanes in order.
//!
//! | Lane | Carries | Rule |
//! |---|---|---|
//! | Control | What the reader answers itself | The reader reads on only with room for its answers; without any for [`LANE_WAIT`] it drops the connection |
//! | Credit | Uploads' and inputs' grants | At most one mark for each; the frame carries its latest credit, and none goes before the answer that names its upload or process |
//! | Data | Answers, process output, exits | Slots and a byte budget a producer waits for |
//! | File | Downloads' bytes and ends | Slots and a byte budget of their own |
//!
//! The writer sends a keepalive after a silence once the handshake is done. A peer that ended its
//! side still gets what is queued: the lanes are written out before the writer ends, for as long
//! as each frame moves within [`LAST_WRITES`].

use std::io::IoSlice;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use agentrun_guest_wire::{GuestFrame, StreamFrame};
use bytes::Bytes;
use parking_lot::Mutex;
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc, watch};
use tokio::time::{Instant, sleep_until};

use crate::frames::{credit_frame, encode_guest};

/// How long the reader waits for the peer to read what the reader answered it.
pub(crate) const LANE_WAIT: Duration = Duration::from_secs(5);

/// How long one frame may take to be written once the peer ended its side.
pub(crate) const LAST_WRITES: Duration = Duration::from_secs(15);

/// The most frames the reader queues for one frame it read.
const ANSWERS_MOST: usize = 4;

/// The bytes of a frame around the ones it carries, at most.
const FRAME_AROUND: usize = 64;

/// What a credit is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CreditOf {
    /// An upload's bytes.
    Upload(u64),
    /// An execution's input.
    Execution(u64),
    /// A session's input.
    Session(u64),
}

/// A credit that one connection is told: the answer that names its upload or process carries the
/// first, and frames of their own what it rises to.
#[derive(Debug)]
pub(crate) struct Credit {
    of: CreditOf,
    up_to: AtomicU64,
    /// What the peer was told last.
    told: AtomicU64,
    /// Whether the answer that carries the first was written.
    answered: AtomicBool,
}

impl Credit {
    /// The credit `first`, which an answer carries.
    pub(crate) fn new(of: CreditOf, first: u64) -> Arc<Credit> {
        Arc::new(Credit {
            of,
            up_to: AtomicU64::new(first),
            told: AtomicU64::new(first),
            answered: AtomicBool::new(false),
        })
    }
}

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

/// A frame, the lane's byte budget it holds until it is written, and the credit it tells first.
#[derive(Debug)]
pub(crate) struct Queued {
    frame: Frame,
    _bytes: OwnedSemaphorePermit,
    tells: Option<Arc<Credit>>,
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

/// A place on a lane for one frame of at most the bytes it was asked for.
#[derive(Debug)]
pub(crate) struct Place<'a> {
    slot: mpsc::Permit<'a, Queued>,
    bytes: OwnedSemaphorePermit,
}

impl Place<'_> {
    /// Queues `frame` in its place, without waiting.
    pub(crate) fn send(mut self, frame: Frame) {
        let past = (self.bytes.num_permits()).saturating_sub(frame.len().max(1));
        // What the frame does not take is free at once.
        drop(self.bytes.split(past));
        self.slot.send(Queued {
            frame,
            _bytes: self.bytes,
            tells: None,
        });
    }
}

impl Lane {
    async fn place(&self, bytes: usize) -> Result<Place<'_>, Closed> {
        let want = u32::try_from(bytes.clamp(1, self.capacity)).unwrap_or(u32::MAX);
        let slot = self.tx.reserve().await.map_err(|_| Closed)?;
        let bytes = Arc::clone(&self.bytes)
            .acquire_many_owned(want)
            .await
            .map_err(|_| Closed)?;
        Ok(Place { slot, bytes })
    }

    async fn send(&self, frame: Frame, tells: Option<Arc<Credit>>) -> Result<(), Closed> {
        let Place { slot, bytes } = self.place(frame.len()).await?;
        slot.send(Queued {
            frame,
            _bytes: bytes,
            tells,
        });
        Ok(())
    }
}

/// The credits that rose and are not yet written, in the order in which they did.
#[derive(Debug, Default)]
struct Marks {
    pending: Vec<Arc<Credit>>,
}

impl Marks {
    /// Marks `credit` where the peer knows what it is for and was told less.
    fn mark(&mut self, credit: &Arc<Credit>) -> bool {
        let rose = credit.up_to.load(Ordering::Acquire) > credit.told.load(Ordering::Acquire);
        if !rose || !credit.answered.load(Ordering::Acquire) {
            return false;
        }
        if !(self.pending.iter()).any(|marked| Arc::ptr_eq(marked, credit)) {
            self.pending.push(Arc::clone(credit));
        }
        true
    }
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
    #[cfg(test)]
    pub(crate) async fn send_data(&self, frame: Frame) -> Result<(), Closed> {
        self.data.send(frame, None).await
    }

    /// Waits for a place on the data lane for a frame that carries at most `data` bytes.
    pub(crate) async fn place_for(&self, data: usize) -> Result<Place<'_>, Closed> {
        self.data.place(data + FRAME_AROUND).await
    }

    /// Queues a control frame on the data lane. One that does not fit a frame is none.
    pub(crate) async fn send_control(&self, frame: &GuestFrame) -> Result<(), Closed> {
        let bytes = encode_guest(frame).map_err(|_| Closed)?;
        self.data.send(Frame::Whole(bytes), None).await
    }

    /// Queues an encoded answer on the data lane; once it is written, the peer hears what the
    /// credit it `tells` rises to.
    pub(crate) async fn send_answer(
        &self,
        bytes: Vec<u8>,
        tells: Option<Arc<Credit>>,
    ) -> Result<(), Closed> {
        self.data.send(Frame::Whole(bytes), tells).await
    }

    /// Queues a frame on the file lane.
    pub(crate) async fn send_file(&self, frame: Frame) -> Result<(), Closed> {
        self.file.send(frame, None).await
    }

    /// Raises `credit` to `up_to` and marks it for writing; a mark already pending carries the
    /// latest.
    pub(crate) fn raise(&self, credit: &Arc<Credit>, up_to: u64) {
        let mut marks = self.marks.lock();
        credit.up_to.fetch_max(up_to, Ordering::AcqRel);
        let marked = marks.mark(credit);
        drop(marks);
        if marked {
            self.marked.notify_one();
        }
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

/// Where a request's operation puts the bytes that come before its answer. They go the way of the
/// answer, so none comes after it.
#[derive(Debug)]
pub struct AnswerData {
    outbox: Outbox,
    request_id: u64,
    sent: u64,
}

impl AnswerData {
    /// The bytes that one frame carries at most.
    pub const CHUNK: usize = 256 << 10;

    pub(crate) fn new(outbox: Outbox, request_id: u64) -> AnswerData {
        AnswerData {
            outbox,
            request_id,
            sent: 0,
        }
    }

    /// Sends `data`, which follows what was sent before it; waits for room. An error says that the
    /// connection ended, and with it whoever asked.
    pub async fn send(&mut self, mut data: Bytes) -> std::io::Result<()> {
        while !data.is_empty() {
            let chunk = data.split_to(data.len().min(AnswerData::CHUNK));
            let length = chunk.len() as u64;
            let frame = crate::frames::response_data(self.request_id, self.sent, chunk)
                .map_err(std::io::Error::other)?;
            (self.outbox.data.send(Frame::Split(frame), None).await)
                .map_err(|Closed| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
            self.sent += length;
        }
        Ok(())
    }
}

/// The reader's side: the control lane.
#[derive(Debug)]
pub(crate) struct ControlLane {
    tx: mpsc::Sender<Vec<u8>>,
}

impl ControlLane {
    /// Waits, for [`LANE_WAIT`] at most, until the lane has room for what the reader answers to
    /// one frame. It alone queues there, so the room stays.
    pub(crate) async fn room(&self) -> Result<(), crate::error::Error> {
        if self.tx.capacity() >= ANSWERS_MOST {
            return Ok(());
        }
        let room = tokio::time::timeout(LANE_WAIT, self.tx.reserve_many(ANSWERS_MOST)).await;
        match room {
            Ok(Ok(_)) => Ok(()),
            _ => crate::error::ControlLaneFullSnafu.fail(),
        }
    }

    /// Queues a frame without waiting; a full lane means the peer stopped reading.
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
    ending: watch::Receiver<Ending>,
}

#[cfg(test)]
impl WriterParts {
    /// The next message on the data lane, where one is queued.
    pub(crate) fn queued(&mut self) -> Option<agentrun_guest_wire::agent::v1::GuestEnvelope> {
        let frame = match self.data.try_recv().ok()?.frame {
            Frame::Whole(bytes) => bytes,
            Frame::Split(split) => split.parts().concat(),
        };
        prost::Message::decode(&frame[4..]).ok()
    }
}

/// How far the connection's end is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Ending {
    /// Both sides are open.
    #[default]
    Open,
    /// The peer ended its side, and may still read what it asked for.
    HalfClosed,
    /// The peer broke the wire, or nobody is there: only what the reader answered is written.
    Broken,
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

/// A connection's lanes and its writer's parts; `ending` tells the writer how the reader ends.
pub(crate) fn lanes(
    sizes: LaneSizes,
    ending: watch::Receiver<Ending>,
) -> (ControlLane, Outbox, WriterParts) {
    let (control_tx, control_rx) = mpsc::channel(sizes.control_frames.max(ANSWERS_MOST));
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
            ending,
        },
    )
}

/// A connection's write side. Once the peer ended its side, a frame that does not move within
/// [`LAST_WRITES`] ends it: nobody reads any more, and nothing else would tell.
struct Bounded<W> {
    writer: W,
    ending: watch::Receiver<Ending>,
}

impl<W: AsyncWrite + Unpin> Bounded<W> {
    async fn frame(&mut self, frame: &Frame) -> std::io::Result<()> {
        let ending = &mut self.ending;
        let over = async {
            if ending
                .wait_for(|ending| *ending != Ending::Open)
                .await
                .is_err()
            {
                return std::future::pending().await;
            }
            tokio::time::sleep(LAST_WRITES).await;
        };
        tokio::select! {
            biased;
            written = write_frame(&mut self.writer, frame) => written,
            () = over => Err(std::io::ErrorKind::TimedOut.into()),
        }
    }

    async fn queued(&mut self, queued: Queued, marks: &Mutex<Marks>) -> std::io::Result<bool> {
        self.frame(&queued.frame).await?;
        let Some(credit) = queued.tells else {
            return Ok(false);
        };
        let mut marks = marks.lock();
        credit.answered.store(true, Ordering::Release);
        Ok(marks.mark(&credit))
    }

    /// Writes the credits that rose since the peer was told.
    async fn credits(&mut self, marks: &Mutex<Marks>) -> std::io::Result<()> {
        let pending = std::mem::take(&mut marks.lock().pending);
        for credit in pending {
            let up_to = credit.up_to.load(Ordering::Acquire);
            let Ok(frame) = credit_frame(credit.of, up_to) else {
                continue;
            };
            credit.told.fetch_max(up_to, Ordering::AcqRel);
            self.frame(&Frame::Whole(frame)).await?;
        }
        Ok(())
    }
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

/// Runs a connection's writer until the reader closes the control lane or a write fails. What the
/// reader answered is written first; of a peer that ended its side, everything queued is. Keepalives
/// start once `keepalive` is set.
pub(crate) async fn run<W: AsyncWrite + Unpin>(
    writer: W,
    mut parts: WriterParts,
    keepalive: Arc<AtomicBool>,
    keepalive_after: Duration,
) -> std::io::Result<()> {
    let keepalive_frame = encode_guest(&GuestFrame::Keepalive(Default::default()))
        .map_err(|_| std::io::Error::other("cannot encode a keepalive"))?;
    let keepalive_frame = Frame::Whole(keepalive_frame);
    let mut writer = Bounded {
        writer,
        ending: parts.ending.clone(),
    };
    let mut deadline = Instant::now() + keepalive_after;
    let result = loop {
        let written = tokio::select! {
            biased;
            control = parts.control.recv() => match control {
                Some(bytes) => writer.frame(&Frame::Whole(bytes)).await,
                None => break write_out(&mut writer, &mut parts).await,
            },
            () = parts.marked.notified() => writer.credits(&parts.marks).await,
            Some(queued) = parts.data.recv() => match writer.queued(queued, &parts.marks).await {
                Ok(true) => writer.credits(&parts.marks).await,
                Ok(false) => Ok(()),
                Err(error) => Err(error),
            },
            Some(queued) = parts.file.recv() => writer.frame(&queued.frame).await,
            () = sleep_until(deadline), if keepalive.load(Ordering::Acquire) => {
                writer.frame(&keepalive_frame).await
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
    let _ = tokio::time::timeout(LAST_WRITES, writer.writer.shutdown()).await;
    result
}

/// Writes what the lanes of an ended connection still hold, where the peer may read it.
async fn write_out<W: AsyncWrite + Unpin>(
    writer: &mut Bounded<W>,
    parts: &mut WriterParts,
) -> std::io::Result<()> {
    if *parts.ending.borrow() != Ending::HalfClosed {
        return Ok(());
    }
    parts.data.close();
    parts.file.close();
    while let Some(queued) = parts.data.recv().await {
        writer.frame(&queued.frame).await?;
    }
    while let Some(queued) = parts.file.recv().await {
        writer.frame(&queued.frame).await?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "writer.test.rs"]
mod tests;
