//! A connection's writer: two bounded lanes and the thread that writes them.
//!
//! | Lane | Carries | Rule |
//! |---|---|---|
//! | Control | What the reader answers itself | The reader waits for room for a moment; without any it drops the connection |
//! | Data | Answers, process output and exits, transfer bytes, credit and ends | A producer waits for room, holding no other lock |
//!
//! The writer writes the control lane first, and a keepalive after a silence once the handshake
//! is done.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_guest_wire::StreamFrame;
use parking_lot::{Condvar, Mutex};

use crate::transport::Transport;

/// One frame to write.
#[derive(Debug)]
pub enum Frame {
    /// A frame in one buffer.
    Whole(Vec<u8>),
    /// A stream frame around its borrowed bytes.
    Split(StreamFrame),
}

impl Frame {
    /// The bytes it is sent as.
    fn len(&self) -> usize {
        match self {
            Frame::Whole(bytes) => bytes.len(),
            Frame::Split(split) => split.parts().iter().map(|part| part.len()).sum(),
        }
    }
}

/// The connection is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Closed;

#[derive(Debug, Default)]
struct Lanes {
    control: VecDeque<Frame>,
    data: VecDeque<Frame>,
    /// The bytes of the data lane.
    data_bytes: usize,
    /// Nothing more is written.
    closed: bool,
    /// Write what is queued, then stop.
    finishing: bool,
}

/// A connection's lanes.
#[derive(Debug)]
pub struct Outbox {
    lanes: Mutex<Lanes>,
    /// The writer waits for a frame.
    ready: Condvar,
    /// Producers wait for room on the data lane.
    room: Condvar,
    control_max: usize,
    data_max: usize,
    bytes_max: usize,
}

/// What the writer does next.
enum Next {
    Write(Frame),
    Silence,
    End,
}

impl Outbox {
    /// Lanes of at most `control_max` and `data_max` frames, the data lane's of `bytes_max` bytes
    /// together unless one frame alone has more.
    pub fn new(control_max: usize, data_max: usize, bytes_max: usize) -> Arc<Outbox> {
        Arc::new(Outbox {
            lanes: Mutex::new(Lanes::default()),
            ready: Condvar::new(),
            room: Condvar::new(),
            control_max: control_max.max(1),
            data_max: data_max.max(1),
            bytes_max,
        })
    }

    /// Queues a frame of the reader's, which waits for room for `patience`: a lane that stays full
    /// means that the peer stopped reading, and the connection closes.
    pub fn control(&self, frame: Frame, patience: Duration) -> Result<(), Closed> {
        let deadline = Instant::now() + patience;
        let mut lanes = self.lanes.lock();
        loop {
            if lanes.closed || lanes.finishing {
                return Err(Closed);
            }
            if lanes.control.len() < self.control_max {
                break;
            }
            if self.room.wait_until(&mut lanes, deadline).timed_out()
                && lanes.control.len() >= self.control_max
            {
                lanes.closed = true;
                drop(lanes);
                self.ready.notify_all();
                self.room.notify_all();
                return Err(Closed);
            }
        }
        lanes.control.push_back(frame);
        drop(lanes);
        self.ready.notify_one();
        Ok(())
    }

    /// Queues a frame on the data lane, waiting for room; the lane's lock is released while it
    /// waits, and the caller holds no other.
    pub fn data(&self, frame: Frame) -> Result<(), Closed> {
        let bytes = frame.len();
        let mut lanes = self.lanes.lock();
        loop {
            if lanes.closed {
                return Err(Closed);
            }
            let fits = lanes.data_bytes.saturating_add(bytes) <= self.bytes_max;
            if lanes.data.is_empty() || (lanes.data.len() < self.data_max && fits) {
                break;
            }
            self.room.wait(&mut lanes);
        }
        lanes.data_bytes += bytes;
        lanes.data.push_back(frame);
        drop(lanes);
        self.ready.notify_one();
        Ok(())
    }

    /// Nothing more is written; every waiting producer fails.
    pub fn close(&self) {
        self.lanes.lock().closed = true;
        self.ready.notify_all();
        self.room.notify_all();
    }

    /// The writer writes what is queued, then stops.
    pub fn finish(&self) {
        self.lanes.lock().finishing = true;
        self.ready.notify_all();
    }

    /// Whether the connection is gone.
    pub fn is_closed(&self) -> bool {
        self.lanes.lock().closed
    }

    /// Frames queued on the data lane.
    #[cfg(test)]
    pub fn queued(&self) -> usize {
        self.lanes.lock().data.len()
    }

    /// Takes every queued frame, the control lane's first.
    #[cfg(test)]
    pub(crate) fn drain(&self) -> Vec<Frame> {
        let mut lanes = self.lanes.lock();
        let mut frames: Vec<Frame> = lanes.control.drain(..).collect();
        frames.extend(lanes.data.drain(..));
        lanes.data_bytes = 0;
        drop(lanes);
        self.room.notify_all();
        frames
    }

    fn next(&self, silence: Duration) -> Next {
        let mut lanes = self.lanes.lock();
        loop {
            if lanes.closed {
                return Next::End;
            }
            let mut next = lanes.control.pop_front();
            if next.is_none() {
                next = lanes.data.pop_front();
                lanes.data_bytes -= next.as_ref().map_or(0, Frame::len);
            }
            if let Some(frame) = next {
                drop(lanes);
                // The reader and the producers wait for room of different lanes.
                self.room.notify_all();
                return Next::Write(frame);
            }
            if lanes.finishing {
                return Next::End;
            }
            if self.ready.wait_for(&mut lanes, silence).timed_out()
                && lanes.control.is_empty()
                && lanes.data.is_empty()
            {
                return Next::Silence;
            }
        }
    }
}

/// Writes one frame in one send. A stream frame's parts are put together in `whole` for it: a copy
/// costs less than the packets and the calls of three sends.
pub fn write_frame(
    transport: &dyn Transport,
    frame: &Frame,
    whole: &mut Vec<u8>,
) -> std::io::Result<()> {
    match frame {
        Frame::Whole(bytes) => transport.send_all(bytes),
        Frame::Split(split) => {
            whole.clear();
            for part in split.parts() {
                whole.extend_from_slice(part);
            }
            transport.send_all(whole)
        }
    }
}

/// Runs a connection's writer until the outbox ends or a write fails; a failed write closes the
/// transport, which ends the reader. Keepalives start once `keepalive` is set.
pub fn run_writer(
    transport: &dyn Transport,
    outbox: &Outbox,
    keepalive: &AtomicBool,
    keepalive_frame: &[u8],
    silence: Duration,
) {
    let mut whole = Vec::new();
    loop {
        let written = match outbox.next(silence) {
            Next::Write(frame) => write_frame(transport, &frame, &mut whole),
            Next::Silence if keepalive.load(Ordering::Acquire) => {
                transport.send_all(keepalive_frame)
            }
            Next::Silence => Ok(()),
            Next::End => break,
        };
        if written.is_err() {
            outbox.close();
            transport.close();
            return;
        }
    }
    outbox.close();
    transport.shutdown_write();
}

#[cfg(test)]
#[path = "outbox.test.rs"]
mod tests;
