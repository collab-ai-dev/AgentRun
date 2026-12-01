use std::io;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use agentrun_metrics::{Counter, Descriptor};
use parking_lot::Mutex;

use super::*;

/// A sink whose bytes the test reads back.
#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Write for Shared {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A sink that blocks its first write until the test lets it go.
struct Gate {
    out: Shared,
    started: Sender<()>,
    release: Receiver<()>,
    first: bool,
}

impl Write for Gate {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.first {
            self.first = false;
            let _ = self.started.send(());
            let _ = self.release.recv();
        }
        self.out.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn events_are_written_in_order_and_flushed_at_stop() {
    static DROPPED: Counter = Counter::new(Descriptor::new(
        "agentrun_test_ordered_dropped_total",
        "Drops.",
    ));
    let out = Shared::default();
    let writer = LossyWriter::new(out.clone(), 16, &DROPPED).unwrap();
    for line in ["one\n", "two\n", "three\n"] {
        writer.enqueue(line.as_bytes());
    }
    writer.stop();
    assert_eq!(&*out.0.lock(), b"one\ntwo\nthree\n");
    assert_eq!(DROPPED.value(), 0);
    // Stopping again does nothing; later events are counted as dropped.
    writer.stop();
    writer.enqueue(b"late\n");
    assert_eq!(DROPPED.value(), 1);
    assert!(format!("{writer:?}").contains("running: false"));
}

#[test]
fn a_full_queue_drops_and_counts_without_waiting() {
    static DROPPED: Counter = Counter::new(Descriptor::new(
        "agentrun_test_full_dropped_total",
        "Drops.",
    ));
    let out = Shared::default();
    let (started_tx, started_rx) = channel();
    let (release_tx, release_rx) = channel();
    let gate = Gate {
        out: out.clone(),
        started: started_tx,
        release: release_rx,
        first: true,
    };
    // The writer gathers lines in a buffer and writes on flush, so the gate's first write is the
    // first batch: one line.
    let writer = LossyWriter::new(gate, 1, &DROPPED).unwrap();
    writer.enqueue(b"a\n");
    started_rx.recv().unwrap();
    // The writer thread is stuck in its write: one line fills the queue, the rest drop.
    writer.enqueue(b"b\n");
    writer.enqueue(b"c\n");
    writer.enqueue(b"d\n");
    assert_eq!(DROPPED.value(), 2);
    release_tx.send(()).unwrap();
    writer.stop();
    assert_eq!(&*out.0.lock(), b"a\nb\n");
}

#[test]
fn a_subscriber_writes_through_the_queue() {
    static DROPPED: Counter = Counter::new(Descriptor::new(
        "agentrun_test_subscriber_dropped_total",
        "Drops.",
    ));
    let out = Shared::default();
    let writer = LossyWriter::new(out.clone(), 64, &DROPPED).unwrap();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!("through the queue");
    });
    // Dropping the subscriber drops the writer, which writes out its queue.
    let text = String::from_utf8(out.0.lock().clone()).unwrap();
    assert!(text.contains("through the queue"), "{text}");
}

#[test]
fn the_process_family_is_named_as_every_process_exports_it() {
    assert_eq!(
        LOG_EVENTS_DROPPED.descriptor().name(),
        "agentrun_log_events_dropped_total"
    );
    assert_eq!(LOSSY_QUEUE_EVENTS, 8_192);
}
