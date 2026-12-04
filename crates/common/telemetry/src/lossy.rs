//! The lossy log writer: the thread that logs never waits for standard error.

use std::fmt;
use std::io::{self, BufWriter, Write};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel};
use std::thread::JoinHandle;

use agentrun_metrics::{Counter, Descriptor};
use snafu::ResultExt;
use tracing_subscriber::fmt::MakeWriter;

use crate::error::{Error, SpawnWriterSnafu};

/// The events the lossy writer's queue holds.
pub const LOSSY_QUEUE_EVENTS: usize = 8_192;

/// The bytes the writer thread gathers before it writes them out; it also writes whenever the
/// queue is empty.
const BATCH_BYTES: usize = 64 * 1024;

/// `agentrun_log_events_dropped_total`: events the lossy writer dropped because its queue was
/// full. Every process exports it, at zero where nothing drops.
pub static LOG_EVENTS_DROPPED: Counter = Counter::new(Descriptor::new(
    "agentrun_log_events_dropped_total",
    "Log events dropped because the queue to the log writer thread was full",
));

enum Message {
    Line(Vec<u8>),
    Stop,
}

/// A log writer whose events go through a bounded queue to a writer thread (`log-writer`), which
/// writes what it drains in batches and flushes whenever the queue is empty. An event that finds
/// the queue full is dropped and counted in [`LOG_EVENTS_DROPPED`].
///
/// The writer thread runs until [`LossyWriter::stop`]; the subscriber that holds the writer lives
/// as long as the process, so the process stops it on its way out (the guard of
/// [`crate::init`] does).
pub struct LossyWriter {
    sender: SyncSender<Message>,
    handle: parking_lot::Mutex<Option<JoinHandle<()>>>,
    dropped: &'static Counter,
}

impl LossyWriter {
    /// A writer to standard error, with a queue of [`LOSSY_QUEUE_EVENTS`].
    pub fn stderr() -> Result<Self, Error> {
        Self::new(io::stderr(), LOSSY_QUEUE_EVENTS, &LOG_EVENTS_DROPPED)
    }

    /// A writer to `sink` with a queue of `capacity` events, counting drops in `dropped`.
    pub fn new<W>(sink: W, capacity: usize, dropped: &'static Counter) -> Result<Self, Error>
    where
        W: Write + Send + 'static,
    {
        let (sender, receiver) = sync_channel(capacity.max(1));
        let handle = std::thread::Builder::new()
            .name("log-writer".to_owned())
            .spawn(move || run_writer(receiver, sink))
            .context(SpawnWriterSnafu)?;
        Ok(Self {
            sender,
            handle: parking_lot::Mutex::new(Some(handle)),
            dropped,
        })
    }

    /// Queues one event's bytes, or drops and counts the event when the queue is full or the
    /// writer has stopped. Never waits.
    pub fn enqueue(&self, line: &[u8]) {
        match self.sender.try_send(Message::Line(line.to_vec())) {
            Ok(()) => {}
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => self.dropped.inc(),
        }
    }

    /// Writes out every queued event and stops the writer thread. Events logged afterwards are
    /// dropped and counted. Stopping twice does nothing.
    pub fn stop(&self) {
        let Some(handle) = self.handle.lock().take() else {
            return;
        };
        // The thread drains the queue up to the stop, so this waits only for that.
        if self.sender.send(Message::Stop).is_ok() {
            // A panicked writer thread has nothing left to write.
            let _ = handle.join();
        }
    }
}

impl Drop for LossyWriter {
    fn drop(&mut self) {
        self.stop();
    }
}

impl fmt::Debug for LossyWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LossyWriter")
            .field("running", &self.handle.lock().is_some())
            .finish_non_exhaustive()
    }
}

/// One event's writer: the formatter writes an event's whole line in one call.
#[derive(Debug)]
pub struct LossyLine<'a> {
    writer: &'a LossyWriter,
}

impl Write for LossyLine<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writer.enqueue(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for LossyWriter {
    type Writer = LossyLine<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        LossyLine { writer: self }
    }
}

fn run_writer<W: Write>(receiver: Receiver<Message>, sink: W) {
    let mut out = BufWriter::with_capacity(BATCH_BYTES, sink);
    // A failed write to standard error has nowhere to be reported; the writer keeps draining so
    // the loggers never wait.
    while let Ok(first) = receiver.recv() {
        let mut next = Some(first);
        while let Some(message) = next.take() {
            match message {
                Message::Line(line) => {
                    let _ = out.write_all(&line);
                }
                Message::Stop => {
                    let _ = out.flush();
                    return;
                }
            }
            next = match receiver.try_recv() {
                Ok(message) => Some(message),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    let _ = out.flush();
                    return;
                }
            };
        }
        let _ = out.flush();
    }
    let _ = out.flush();
}

#[cfg(test)]
#[path = "lossy.test.rs"]
mod tests;
