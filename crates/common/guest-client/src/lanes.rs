//! The two tasks of a connection: one writes it and one reads it.
//!
//! What is written waits in lanes. Requests and other short frames go first, many in one write; the
//! bytes of input and uploads follow, one frame between two rounds of short ones. Credit and the
//! word that a transfer is given up are noted without waiting, from whatever takes a stream or
//! drops it, and the newest credit of a stream takes the place of an older one.

use std::io::IoSlice;
use std::sync::Arc;
use std::time::Duration;

use agentrun_guest_wire::agent::v1::output_credit::Process as Credited;
use agentrun_guest_wire::agent::v1::{
    self as pb, FileCredit, HostEnvelope, OutputCredit, host_envelope,
};
use agentrun_guest_wire::operations::{GuestFrame, HostFrame, OutputStream, ProcessKind};
use agentrun_guest_wire::{
    FrameBuffer, Keepalive, StreamFrame, decode_control_json, decode_guest, encode_control,
    encode_host,
};
use ahash::AHashMap;
use parking_lot::Mutex;
use snafu::{OptionExt, ResultExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Notify, mpsc, watch};

use crate::error::{ClosedSnafu, Error, IoSnafu, UnexpectedSnafu, WireSnafu};
use crate::process::ProcessKey;
use crate::routes::{Ended, Inner};

/// Short frames are gathered into writes of about this many bytes, and small frames are read as
/// many at once.
pub(crate) const BLOCK: usize = 64 << 10;

/// How long a connection that the client ended may take to send what waits for it.
const LAST_WRITES: Duration = Duration::from_secs(1);

/// What a credit is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CreditOf {
    Output(ProcessKey, OutputStream),
    Download(u64),
}

/// A frame of the lane that keeps its order: input, uploads, and the requests about a session that
/// follow its input.
#[derive(Debug)]
pub(crate) enum Bulk {
    Frame(Vec<u8>),
    Stream(StreamFrame),
}

#[derive(Debug, Default)]
struct Notes {
    credits: AHashMap<CreditOf, u64>,
    frames: Vec<HostFrame>,
}

/// What waits for the task that writes.
#[derive(Debug)]
pub(crate) struct Outbox {
    control: mpsc::Sender<Vec<u8>>,
    bulk: mpsc::Sender<Bulk>,
    notes: Mutex<Notes>,
    noted: Notify,
}

/// The ends of the lanes that the writer has.
#[derive(Debug)]
pub(crate) struct Lanes {
    control: mpsc::Receiver<Vec<u8>>,
    bulk: mpsc::Receiver<Bulk>,
}

/// Lanes of `control` short frames and `bulk` frames of bytes.
pub(crate) fn lanes(control: usize, bulk: usize) -> (Outbox, Lanes) {
    let (control, control_rx) = mpsc::channel(control.max(1));
    let (bulk, bulk_rx) = mpsc::channel(bulk.max(1));
    let outbox = Outbox {
        control,
        bulk,
        notes: Mutex::default(),
        noted: Notify::new(),
    };
    let lanes = Lanes {
        control: control_rx,
        bulk: bulk_rx,
    };
    (outbox, lanes)
}

fn ended<E>(_: E) -> Error {
    ClosedSnafu {
        reason: "nothing is written to it any more",
    }
    .build()
}

impl Outbox {
    /// Queues a short frame.
    pub(crate) async fn control(&self, frame: Vec<u8>) -> Result<(), Error> {
        self.control.send(frame).await.map_err(ended)
    }

    /// A place for a frame of the lane that keeps its order. Whoever stops waiting for it sent
    /// nothing.
    pub(crate) async fn bulk(&self) -> Result<mpsc::Permit<'_, Bulk>, Error> {
        self.bulk.reserve().await.map_err(ended)
    }

    /// Notes that the agent may send `of` as far as `up_to`.
    pub(crate) fn credit(&self, of: CreditOf, up_to: u64) {
        let mut notes = self.notes.lock();
        let noted = notes.credits.entry(of).or_default();
        *noted = (*noted).max(up_to);
        drop(notes);
        self.noted.notify_one();
    }

    /// Notes a frame that nobody waits for.
    pub(crate) fn note(&self, frame: HostFrame) {
        self.notes.lock().frames.push(frame);
        self.noted.notify_one();
    }

    /// Moves what is noted, and short frames up to a block, into `batch`.
    fn gather(
        &self,
        control: &mut mpsc::Receiver<Vec<u8>>,
        batch: &mut Vec<u8>,
    ) -> Result<(), agentrun_guest_wire::Error> {
        let notes = std::mem::take(&mut *self.notes.lock());
        for (of, up_to) in notes.credits {
            batch.extend_from_slice(&credit_frame(of, up_to)?);
        }
        for frame in &notes.frames {
            batch.extend_from_slice(&encode_control(frame)?);
        }
        while batch.len() < BLOCK
            && let Ok(frame) = control.try_recv()
        {
            batch.extend_from_slice(&frame);
        }
        Ok(())
    }
}

fn credit_frame(of: CreditOf, up_to: u64) -> Result<Vec<u8>, agentrun_guest_wire::Error> {
    let payload = match of {
        CreditOf::Download(transfer_id) => {
            host_envelope::Payload::FileCredit(FileCredit { transfer_id, up_to })
        }
        CreditOf::Output(process, stream) => {
            let stream = match stream {
                OutputStream::Stdout => pb::OutputStream::Stdout,
                OutputStream::Stderr => pb::OutputStream::Stderr,
                OutputStream::Pty => pb::OutputStream::Pty,
            };
            host_envelope::Payload::OutputCredit(OutputCredit {
                process: Some(match process.kind {
                    ProcessKind::Execution => Credited::ExecutionId(process.id),
                    ProcessKind::Session => Credited::SessionId(process.id),
                }),
                stream: stream as i32,
                up_to,
            })
        }
    };
    encode_host(&HostEnvelope {
        payload: Some(payload),
    })
}

/// Writes the connection until it ends. One that the client ended still gets what waits, for a
/// moment.
pub(crate) async fn write_loop<W: AsyncWrite + Unpin>(
    mut writer: W,
    mut lanes: Lanes,
    inner: Arc<Inner>,
) {
    let mut closed = inner.closed.subscribe();
    let overdue = async {
        if ended_with_drain(&mut closed).await {
            tokio::time::sleep(LAST_WRITES).await;
        }
    };
    let failed = tokio::select! {
        written = write_frames(&mut writer, &mut lanes, &inner) => written.err(),
        () = overdue => None,
    };
    if let Some(error) = failed {
        inner.close(&format!("a write to the agent failed: {error}"), false);
    }
}

/// Waits until the connection ends; answers whether what waits still goes out.
async fn ended_with_drain(closed: &mut watch::Receiver<Option<Ended>>) -> bool {
    match closed.wait_for(Option::is_some).await {
        Ok(ended) => ended.as_ref().is_some_and(|ended| ended.drains),
        Err(_) => false,
    }
}

async fn write_frames<W: AsyncWrite + Unpin>(
    writer: &mut W,
    lanes: &mut Lanes,
    inner: &Inner,
) -> std::io::Result<()> {
    let keepalive =
        encode_control(&HostFrame::Keepalive(Keepalive {})).map_err(std::io::Error::other)?;
    let mut closed = inner.closed.subscribe();
    let mut batch = Vec::new();
    let mut unflushed = false;
    loop {
        // Nothing is queued any more once the connection ended; what is there goes out.
        let ended = closed.borrow().is_some();
        if ended {
            lanes.control.close();
            lanes.bulk.close();
        }
        (inner.outbox)
            .gather(&mut lanes.control, &mut batch)
            .map_err(std::io::Error::other)?;
        let short = !batch.is_empty();
        if short {
            writer.write_all(&batch).await?;
            batch.clear();
            batch.shrink_to(BLOCK);
            unflushed = true;
        }
        if let Ok(frame) = lanes.bulk.try_recv() {
            write_bulk(writer, frame).await?;
            unflushed = true;
            continue;
        }
        if short {
            continue;
        }
        if ended {
            return writer.shutdown().await;
        }
        if std::mem::take(&mut unflushed) {
            writer.flush().await?;
        }
        tokio::select! {
            biased;
            _ = ended_with_drain(&mut closed) => {}
            () = inner.outbox.noted.notified() => {}
            Some(frame) = lanes.control.recv() => batch.extend_from_slice(&frame),
            Some(frame) = lanes.bulk.recv() => {
                write_bulk(writer, frame).await?;
                unflushed = true;
            }
            () = tokio::time::sleep(inner.config.keepalive_after) => {
                batch.extend_from_slice(&keepalive);
            }
        }
    }
}

async fn write_bulk<W: AsyncWrite + Unpin>(writer: &mut W, frame: Bulk) -> std::io::Result<()> {
    match frame {
        Bulk::Frame(frame) => writer.write_all(&frame).await,
        Bulk::Stream(frame) => write_parts(writer, frame.parts()).await,
    }
}

/// Writes the parts of a frame in vectored writes until every byte is written.
async fn write_parts<W: AsyncWrite + Unpin>(
    writer: &mut W,
    parts: [&[u8]; 3],
) -> std::io::Result<()> {
    let mut slices = parts.map(IoSlice::new);
    let mut bufs = &mut slices[..];
    IoSlice::advance_slices(&mut bufs, 0);
    while !bufs.is_empty() {
        let n = writer.write_vectored(bufs).await?;
        if n == 0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        IoSlice::advance_slices(&mut bufs, n);
    }
    Ok(())
}

/// Reads the connection until it ends, and ends it where the agent fell silent or broke the wire.
pub(crate) async fn read_loop<R: AsyncRead + Unpin>(
    mut reader: R,
    mut buffer: FrameBuffer,
    inner: Arc<Inner>,
) {
    let mut closed = inner.closed.subscribe();
    let reason = tokio::select! {
        reason = read_frames(&mut reader, &mut buffer, &inner) => reason,
        _ = ended_with_drain(&mut closed) => return,
    };
    tracing::debug!(%reason, "agent session ended");
    inner.close(&reason, false);
}

async fn read_frames<R: AsyncRead + Unpin>(
    reader: &mut R,
    buffer: &mut FrameBuffer,
    inner: &Arc<Inner>,
) -> String {
    let silence = inner.config.silence;
    loop {
        let frame = match buffer.next_frame() {
            Ok(frame) => frame,
            Err(error) => return format!("the agent broke the wire: {error}"),
        };
        if let Some(payload) = frame {
            match inner.dispatch(payload) {
                Ok(()) => continue,
                Err(error) => return format!("the agent broke the wire: {error}"),
            }
        }
        match tokio::time::timeout(silence, reader.read_buf(buffer.space())).await {
            Err(_) => return format!("the agent was silent for {silence:?}"),
            Ok(Err(error)) => return format!("a read from the agent failed: {error}"),
            Ok(Ok(0)) if buffer.is_empty() => {
                return "the agent closed the connection".to_string();
            }
            Ok(Ok(0)) => return "the agent closed the connection inside a frame".to_string(),
            Ok(Ok(_)) => {}
        }
    }
}

/// Reads one control frame during the handshake.
pub(crate) async fn read_control<R: AsyncRead + Unpin>(
    reader: &mut R,
    buffer: &mut FrameBuffer,
) -> Result<GuestFrame, Error> {
    let payload = loop {
        if let Some(payload) = buffer.next_frame().context(WireSnafu)? {
            break payload;
        }
        let read = reader.read_buf(buffer.space()).await.context(IoSnafu)?;
        (read > 0).then_some(()).context(ClosedSnafu {
            reason: "the agent closed the connection in the handshake",
        })?;
    };
    match decode_guest(payload).context(WireSnafu)?.payload {
        Some(pb::guest_envelope::Payload::ControlJson(json)) => {
            decode_control_json::<GuestFrame>(&json).context(WireSnafu)
        }
        _ => UnexpectedSnafu {
            what: "a stream's bytes in the handshake",
        }
        .fail(),
    }
}
