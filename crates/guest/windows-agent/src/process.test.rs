use std::io::Cursor;
use std::sync::atomic::AtomicBool;

use agentrun_guest_wire::agent::v1::{self as pb, guest_envelope};

use super::*;

/// An attach from the first byte with no bound.
const WHOLE: Wanted<'static> = Wanted {
    offsets: &[],
    window: None,
};

/// A pipe the test reads back.
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct Control {
    killed: AtomicBool,
}

impl ProcessControl for Control {
    fn kill(&self) -> std::io::Result<()> {
        self.killed.store(true, Ordering::Release);
        Ok(())
    }

    fn wait(&self) -> std::io::Result<u32> {
        Ok(4_294_967_295)
    }

    fn end_descendants(&self) {}
}

fn process(replay: u64) -> Arc<Process> {
    Arc::new(Process::new(
        1,
        None,
        100,
        Arc::new(Control::default()),
        replay,
        8,
        false,
    ))
}

#[test]
fn a_ring_keeps_its_last_bytes_by_offset() {
    let mut ring = Ring::new(6);
    ring.push(Bytes::from_static(b"abcd"));
    ring.push(Bytes::from_static(b"efgh"));
    assert_eq!((ring.start(), ring.end()), (2, 8));
    assert_eq!(ring.read(0, 10), Some((2, Bytes::from_static(b"cd"))));
    assert_eq!(ring.read(5, 2), Some((5, Bytes::from_static(b"fg"))));
    assert_eq!(ring.read(8, 10), None);
}

#[test]
fn input_is_taken_once_by_offset() {
    let process = process(16);
    assert!(
        process
            .offer_input(0, Bytes::from_static(b"abc"), false)
            .is_ok()
    );
    // A resend of bytes taken is skipped; the new suffix is taken.
    assert!(
        process
            .offer_input(1, Bytes::from_static(b"bcde"), false)
            .is_ok()
    );
    assert_eq!(
        process.offer_input(9, Bytes::from_static(b"x"), false),
        Err(InputRefused {
            accepted: 5,
            ended: false
        })
    );
    // The queue holds 8 bytes.
    assert_eq!(
        process.offer_input(5, Bytes::from_static(b"wxyz"), false),
        Err(InputRefused {
            accepted: 5,
            ended: false
        })
    );
    assert!(
        process
            .offer_input(5, Bytes::from_static(b"f"), true)
            .is_ok()
    );
    assert_eq!(
        process.offer_input(6, Bytes::from_static(b"g"), false),
        Err(InputRefused {
            accepted: 6,
            ended: true
        })
    );
    let fed = Arc::new(Mutex::new(Vec::new()));
    process.feed(Box::new(Shared(Arc::clone(&fed))));
    assert_eq!(*fed.lock(), b"abcdef");
}

/// An output frame's stream, offset and bytes.
type Output = (i32, u64, Vec<u8>);

fn decode(frame: Frame) -> (Option<Output>, Option<GuestFrame>) {
    let bytes = match frame {
        Frame::Whole(bytes) => bytes,
        Frame::Split(split) => split.to_vec(),
    };
    let envelope = agentrun_guest_wire::decode_guest(Bytes::from(bytes[4..].to_vec())).unwrap();
    match envelope.payload.unwrap() {
        guest_envelope::Payload::ExecutionOutput(pb::ExecutionOutput {
            stream,
            data,
            offset,
            ..
        }) => (Some((stream, offset, data.to_vec())), None),
        guest_envelope::Payload::ControlJson(json) => (
            None,
            Some(agentrun_guest_wire::decode_control_json(&json).unwrap()),
        ),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn an_attach_replays_then_forwards_then_exits() {
    let process = process(64);
    assert!(!process.pump(0, Box::new(Cursor::new(b"hello".to_vec())), 3));
    assert!(!process.pump(1, Box::new(Cursor::new(b"oops".to_vec())), 64));
    let outbox = Outbox::new(4, 64, 1 << 20);
    let attached = process.attach(
        7,
        Arc::clone(&outbox),
        Wanted {
            offsets: &[StreamOffset {
                stream: OutputStreamName::Stdout,
                offset: 2,
            }],
            window: None,
        },
    );
    assert_eq!(attached.output[0].from, 2);
    assert_eq!(attached.output[0].to, 5);
    assert_eq!(attached.output[1].from, 0);
    assert!(process.wait());
    process.forward(attached.generation, &outbox, 64);
    let frames: Vec<_> = outbox.drain().into_iter().map(decode).collect();
    // Each stream arrives in order from its replay offset, a frame per kept chunk.
    for (stream, from, bytes) in [(1, 2, b"llo".as_slice()), (2, 0, b"oops".as_slice())] {
        let mut next = from;
        let mut joined = Vec::new();
        for (_, offset, data) in frames
            .iter()
            .filter_map(|(out, _)| out.clone())
            .filter(|(s, _, _)| *s == stream)
        {
            assert_eq!(offset, next);
            next += data.len() as u64;
            joined.extend(data);
        }
        assert_eq!(joined, bytes);
    }
    let Some((None, Some(GuestFrame::Exit(exit)))) = frames.last().cloned() else {
        panic!("no exit last");
    };
    assert_eq!(exit.result.exit_code, 4_294_967_295);
    assert!(process.finished());
}

#[test]
fn a_later_attach_takes_the_output_over() {
    let process = process(64);
    let first = Outbox::new(4, 4, 1 << 20);
    let second = Outbox::new(4, 4, 1 << 20);
    let old = process.attach(1, Arc::clone(&first), WHOLE);
    let new = process.attach(2, Arc::clone(&second), WHOLE);
    assert_ne!(old.generation, new.generation);
    // The old forwarder returns at once, and its connection hears that it lost the output.
    process.forward(old.generation, &first, 64);
    let told: Vec<_> = first.drain().into_iter().map(decode).collect();
    let [(None, Some(GuestFrame::Detached(detached)))] = &told[..] else {
        panic!("not told: {told:?}");
    };
    assert_eq!((detached.kind, detached.id), (ProcessKind::Execution, 1));
    assert_eq!(second.queued(), 0);
    process.detach(1);
    assert!(process.state.lock().attachment.is_some());
    process.detach(2);
    assert!(process.state.lock().attachment.is_none());
}

#[test]
fn the_table_bounds_running_and_forgets_the_oldest_exited() {
    let mut table = ProcessTable::new(2, 1);
    let control: Arc<dyn ProcessControl> = Arc::new(Control::default());
    let start = |table: &mut ProcessTable, name: Option<&str>| -> u64 {
        let reservation = table.reserve(name).unwrap();
        let process = Arc::new(Process::new(
            reservation.id,
            name.map(str::to_string),
            0,
            Arc::clone(&control),
            8,
            8,
            false,
        ));
        table.insert(process);
        reservation.id
    };
    let a = start(&mut table, Some("server"));
    assert_eq!(
        table.reserve(Some("server")).unwrap_err(),
        Reserve::NameRunning(a)
    );
    let b = start(&mut table, None);
    assert_eq!(table.reserve(None).unwrap_err(), Reserve::Exhausted);
    table.finished(a);
    table.finished(b);
    assert_eq!(table.running(), 0);
    // The name is free once its execution ended; the start forgets the oldest exited.
    let reservation = table.reserve(Some("server")).unwrap();
    assert_eq!(
        reservation
            .evicted
            .iter()
            .map(|process| process.id)
            .collect::<Vec<_>>(),
        vec![a]
    );
    table.abandon(reservation.id, Some("server"));
    assert!(table.get(a).is_none());
    assert!(table.get(b).is_some());
    assert!(table.reserve(Some("server")).is_ok());
}

#[test]
fn an_execution_that_no_thread_serves_is_killed_and_exited() {
    let control = Arc::new(Control::default());
    let process = Process::new(1, None, 100, Arc::<Control>::clone(&control), 8, 8, false);
    process.abandon();
    assert!(process.finished());
    assert!(control.killed.load(Ordering::Acquire));
    let attached = process.attach(1, Outbox::new(1, 1, 1 << 20), WHOLE);
    assert_eq!(attached.exit_code, Some(-1));
    assert!(
        process
            .offer_input(0, Bytes::from_static(b"x"), false)
            .is_err()
    );
    // A thread that did start ends it no second time.
    assert!(!process.pump(0, Box::new(std::io::empty()), 8));
}

#[test]
fn the_table_knows_a_desktop_helper_while_it_runs() {
    let mut table = ProcessTable::new(4, 4);
    let reservation = table.reserve(None).unwrap();
    table.insert(Arc::new(Process::new(
        reservation.id,
        None,
        0,
        Arc::new(Control::default()),
        8,
        8,
        true,
    )));
    assert!(table.runs_desktop_helper());
    table.finished(reservation.id);
    assert!(!table.runs_desktop_helper());
}

/// The frames of an outbox once `count` of them wait, decoded.
fn frames_of(outbox: &Outbox, count: usize) -> Vec<(Option<Output>, Option<GuestFrame>)> {
    for _ in 0..500 {
        if outbox.queued() >= count {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // One too many would come now.
    std::thread::sleep(std::time::Duration::from_millis(20));
    outbox.drain().into_iter().map(decode).collect()
}

#[test]
fn a_stream_goes_as_far_as_its_client_takes_it() {
    let process = process(64);
    process.pump(0, Box::new(Cursor::new(b"0123456789".to_vec())), 64);
    process.pump(1, Box::new(Cursor::new(b"e".to_vec())), 64);
    process.wait();
    let outbox = Outbox::new(4, 64, 1 << 20);
    let wanted = Wanted {
        offsets: &[],
        window: Some(4),
    };
    let attached = process.attach(1, Arc::clone(&outbox), wanted);
    let forwarder = {
        let (process, outbox) = (Arc::clone(&process), Arc::clone(&outbox));
        std::thread::spawn(move || process.forward(attached.generation, &outbox, 64))
    };
    // A stream whose client takes no more holds up neither the other one nor the exit's order.
    let first = frames_of(&outbox, 2);
    assert_eq!(first[0].0, Some((1, 0, b"0123".to_vec())));
    assert_eq!(first[1].0, Some((2, 0, b"e".to_vec())));
    assert_eq!(first.len(), 2);
    // Another connection grants nothing here.
    process.grant_output(2, OutputStream::Stdout, 100);
    process.grant_output(1, OutputStream::Stdout, 6);
    process.grant_output(1, OutputStream::Stdout, 5);
    let next = frames_of(&outbox, 1);
    assert_eq!(next[0].0, Some((1, 4, b"45".to_vec())));
    assert_eq!(next.len(), 1);
    process.grant_all_output(1);
    forwarder.join().unwrap();
    let last = frames_of(&outbox, 2);
    assert_eq!(last[0].0, Some((1, 6, b"6789".to_vec())));
    assert!(matches!(last[1].1, Some(GuestFrame::Exit(_))));
}

#[test]
fn a_client_may_send_as_far_as_the_process_read_and_a_window() {
    let process = process(16);
    assert!(
        process
            .offer_input(0, Bytes::from_static(b"12345678"), false)
            .is_ok()
    );
    let outbox = Outbox::new(4, 64, 1 << 20);
    let attached = process.attach(1, Arc::clone(&outbox), WHOLE);
    assert_eq!((attached.input_offset, attached.input_credit), (8, 8));
    let fed = Arc::new(Mutex::new(Vec::new()));
    let (feeder, forwarder) = {
        let (feeding, pipe) = (Arc::clone(&process), Shared(Arc::clone(&fed)));
        let (process, outbox) = (Arc::clone(&process), Arc::clone(&outbox));
        (
            std::thread::spawn(move || feeding.feed(Box::new(pipe))),
            std::thread::spawn(move || process.forward(attached.generation, &outbox, 64)),
        )
    };
    for _ in 0..500 {
        if outbox.queued() > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let Frame::Whole(told) = outbox.drain().remove(0) else {
        panic!("no credit");
    };
    let told = agentrun_guest_wire::decode_guest(Bytes::from(told[4..].to_vec())).unwrap();
    let Some(guest_envelope::Payload::ExecutionCredit(credit)) = told.payload else {
        panic!("no credit: {told:?}");
    };
    assert_eq!((credit.execution_id, credit.up_to), (1, 16));
    assert!(
        process
            .offer_input(8, Bytes::from_static(b"abcdefgh"), true)
            .is_ok()
    );
    feeder.join().unwrap();
    assert_eq!(*fed.lock(), b"12345678abcdefgh");
    process.detach(1);
    forwarder.join().unwrap();
    // It ended: nothing tells of more.
    assert_eq!(outbox.queued(), 0);
}

#[test]
fn the_exit_alone_takes_nobodys_place() {
    let process = process(64);
    let first = process.watch(2).unwrap();
    let second = process.watch(2).unwrap();
    assert!(process.watch(2).is_none(), "at the bound");
    let gone = Outbox::new(1, 1, 1);
    gone.close();
    second.follow(&gone);
    let outbox = Outbox::new(1, 4, 1 << 20);
    let waiting = {
        let outbox = Arc::clone(&outbox);
        std::thread::spawn(move || first.follow(&outbox))
    };
    process.pump(0, Box::new(Cursor::new(b"unread".to_vec())), 64);
    process.pump(1, Box::new(std::io::empty()), 64);
    assert_eq!(outbox.queued(), 0);
    process.wait();
    waiting.join().unwrap();
    let told: Vec<_> = outbox.drain().into_iter().map(decode).collect();
    assert!(matches!(told[..], [(None, Some(GuestFrame::Exit(_)))]));
    assert!(process.watch(2).is_some());
    assert!(process.state.lock().attachment.is_none());
}
