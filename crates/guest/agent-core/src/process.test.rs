use std::sync::atomic::AtomicU64;

use agentrun_agent_state::{ByteBudget, ProcessKind, ProcessRef, RingLimits};
use agentrun_guest_wire::agent::v1::{GuestEnvelope, guest_envelope};
use agentrun_guest_wire::operations::OutputStreamName;

use super::*;
use crate::platform::BoxFuture;
use crate::writer::{ControlLane, Ending, LaneSizes, WriterParts};

struct Inert;

impl ProcessControl for Inert {
    fn signal(&self, _signal: Signal) -> std::io::Result<()> {
        Ok(())
    }

    fn resize(&self, _rows: u16, _columns: u16) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    fn exited(&self) -> BoxFuture<ExitInfo> {
        Box::pin(std::future::pending())
    }

    fn reap(&self) {}
}

fn budgets(process_input: u64, input_pool: u64) -> Budgets {
    Budgets {
        rings: RingLimits { floor: 4, max: 16 },
        output: ByteBudget::new(100),
        inputs: InputLimits {
            floor: 2,
            max: process_input,
        },
        input: ByteBudget::new(input_pool),
        lingering: AtomicUsize::new(0),
    }
}

fn process_with(streams: &[OutputStream], budgets: Budgets) -> Arc<Process> {
    Arc::new(Process::new(
        ProcessRef {
            kind: ProcessKind::Execution,
            id: 1,
        },
        None,
        10,
        streams,
        Box::new(Inert),
        Arc::new(budgets),
    ))
}

fn process(streams: &[OutputStream]) -> Arc<Process> {
    process_with(streams, budgets(8, 8))
}

fn lanes() -> (Outbox, WriterParts) {
    let (_, outbox, parts) = all_lanes();
    (outbox, parts)
}

/// The lanes with the reader's own, whose end is the writer's.
fn all_lanes() -> (ControlLane, Outbox, WriterParts) {
    let sizes = LaneSizes {
        control_frames: 4,
        data_slots: 16,
        data_bytes: 1 << 20,
        file_slots: 4,
        file_bytes: 4096,
    };
    crate::writer::lanes(sizes, watch::Sender::new(Ending::Open).subscribe())
}

fn attach(process: &Arc<Process>, outbox: &Outbox, window: Option<u64>) -> Found {
    process.attach(Attach {
        connection: 1,
        outbox,
        held: &[],
        window,
    })
}

/// Sends the next frame of `attached`: what it was.
async fn send(process: &Process, attached: &Attached, outbox: &Outbox) -> Sent {
    let place = outbox.place_for(FRAME_DATA).await.unwrap();
    process.send_next(attached.generation, place)
}

/// The output frame on the lane: its stream, its offset and its length.
fn output(parts: &mut WriterParts) -> (OutputStream, u64, usize) {
    match parts.queued().unwrap().payload {
        Some(guest_envelope::Payload::ExecutionOutput(output)) => {
            let stream = crate::frames::stream_of(output.stream).unwrap();
            (stream, output.offset, output.data.len())
        }
        other => panic!("{other:?}"),
    }
}

fn control(parts: &mut WriterParts) -> GuestFrame {
    match parts.queued().unwrap().payload {
        Some(guest_envelope::Payload::ControlJson(json)) => serde_json::from_slice(&json).unwrap(),
        other => panic!("{other:?}"),
    }
}

fn text(text: &'static str) -> Bytes {
    Bytes::from_static(text.as_bytes())
}

#[test]
fn input_past_the_credit_is_taken_as_far_as_the_process_and_the_pool_have_room() {
    let process = process_with(&[OutputStream::Stdout], budgets(8, 3));
    let pool = &process.budgets.input;
    assert_eq!(
        process.offer_input(0, text("0123456789"), false),
        InputResult::Short { accepted: 5 }
    );
    assert_eq!(pool.used(), 3);
    assert_eq!(
        process.offer_input(5, text("5"), false),
        InputResult::Short { accepted: 5 }
    );
    assert_eq!(
        process.offer_input(9, text("9"), false),
        InputResult::Gap { accepted: 5 }
    );
    // The process read what was queued: room again.
    process.fed(5);
    assert_eq!(
        process.offer_input(5, text("56"), true),
        InputResult::Taken { accepted: 7 }
    );
    assert_eq!(
        process.offer_input(7, text("x"), false),
        InputResult::Closed { accepted: 7 }
    );
    process.fed(2);
    assert_eq!(pool.used(), 0);
}

#[test]
fn processes_that_ask_at_once_are_never_promised_the_same_room() {
    const PROCESSES: usize = 4;
    const ROOM: u64 = 10;
    // Room for one frame and a half: whoever comes second finds less than it saw.
    let frame = text("0123456 b");
    let rounds: Vec<(Arc<Budgets>, AtomicU64)> = (0..2_000)
        .map(|_| (Arc::new(budgets(1 << 20, ROOM)), AtomicU64::new(0)))
        .collect();
    let together = std::sync::Barrier::new(PROCESSES);
    std::thread::scope(|scope| {
        for id in 1..=PROCESSES as u64 {
            let (rounds, together, frame) = (&rounds, &together, &frame);
            scope.spawn(move || {
                for (budgets, promised) in rounds {
                    let reference = ProcessRef {
                        kind: ProcessKind::Execution,
                        id,
                    };
                    let budgets = Arc::clone(budgets);
                    let process = Process::new(reference, None, 10, &[], Box::new(Inert), budgets);
                    together.wait();
                    let result = process.offer_input(0, frame.clone(), false);
                    let (InputResult::Taken { accepted } | InputResult::Short { accepted }) =
                        result
                    else {
                        panic!("{result:?}");
                    };
                    // Every byte that was acknowledged is in the queue.
                    let state = process.state.lock();
                    let queued: usize = state.queue.iter().map(Bytes::len).sum();
                    assert_eq!(queued as u64, accepted);
                    promised.fetch_add(accepted, Ordering::AcqRel);
                }
            });
        }
    });
    for (budgets, promised) in &rounds {
        // Each has its floor, and the pool once.
        let floors = PROCESSES as u64 * budgets.inputs.floor;
        assert_eq!(promised.load(Ordering::Acquire), floors + ROOM);
        assert_eq!(budgets.input.used(), ROOM);
    }
}

#[test]
fn a_frame_that_is_refused_holds_no_room() {
    let process = process(&[OutputStream::Stdout]);
    let pool = &process.budgets.input;
    assert_eq!(
        process.offer_input(3, text("gap"), false),
        InputResult::Gap { accepted: 0 }
    );
    assert_eq!(
        process.offer_input(0, text("abcd"), true),
        InputResult::Taken { accepted: 4 }
    );
    assert_eq!(
        process.offer_input(4, text("ef"), false),
        InputResult::Closed { accepted: 4 }
    );
    // Sent again, its bytes are known: no room is held for them.
    assert_eq!(
        process.offer_input(0, text("abcd"), true),
        InputResult::Taken { accepted: 4 }
    );
    assert_eq!(pool.used(), 2);
}

/// Input is granted as the process reads, and all of it once nobody does: the client that waits
/// goes on, and is refused.
#[tokio::test]
async fn a_client_hears_of_the_input_the_process_read_and_of_its_end() {
    let process = process(&[]);
    let (_control, outbox, parts) = all_lanes();
    let found = attach(&process, &outbox, None);
    assert_eq!((found.input_offset, found.input_credit), (0, 2));
    let credit = Some(Arc::clone(&found.attached.input));
    let answer = encode_guest(&GuestFrame::Keepalive(Default::default())).unwrap();
    outbox.send_answer(answer, credit).await.unwrap();
    let (agent_side, mut host) = tokio::io::duplex(4096);
    let writer = tokio::spawn(crate::writer::run(
        agent_side,
        parts,
        Arc::new(AtomicBool::new(false)),
        Duration::from_secs(60),
    ));
    let mut next = async || {
        let length = host.read_u32().await.unwrap() as usize;
        let mut payload = vec![0; length];
        host.read_exact(&mut payload).await.unwrap();
        let envelope: GuestEnvelope = prost::Message::decode(&payload[..]).unwrap();
        match envelope.payload {
            Some(guest_envelope::Payload::ExecutionCredit(credit)) => Some(credit.up_to),
            _ => None,
        }
    };
    assert_eq!(next().await, None);
    process.offer_input(0, text("ab"), false);
    process.fed(2);
    assert_eq!(next().await, Some(6));
    process.offer_input(2, text("cd"), false);
    process.input_broken();
    assert_eq!(next().await, Some(u64::MAX));
    assert_eq!(
        process.offer_input(4, text("ef"), false),
        InputResult::Closed { accepted: 4 }
    );
    // One that attaches after it waits for nothing.
    assert_eq!(attach(&process, &outbox, None).input_credit, u64::MAX);
    assert_eq!(process.budgets.input.used(), 0);
    writer.abort();
}

#[tokio::test]
async fn an_attach_replays_from_the_offset_held_or_the_first_byte_kept() {
    let process = process(&[OutputStream::Stdout, OutputStream::Stderr]);
    let (outbox, _parts) = lanes();
    process.push(0, text("0123456789"));
    let from = |connection, offset| {
        process.attach(Attach {
            connection,
            outbox: &outbox,
            held: &[StreamOffset {
                stream: OutputStreamName::Stdout,
                offset,
            }],
            window: None,
        })
    };
    let first = from(1, 3);
    assert_eq!(
        first.output,
        vec![
            StreamReplay {
                stream: OutputStreamName::Stdout,
                from: 3,
                to: 10
            },
            StreamReplay {
                stream: OutputStreamName::Stderr,
                from: 0,
                to: 0
            },
        ]
    );
    assert_eq!((first.input_offset, first.exit_code), (0, None));
    // A later attach takes over; an offset past the end is held at the end.
    let second = from(2, 99);
    assert_eq!(second.output[0].from, 10);
    let next = |attached: &Attached, connection| process.next_for(attached.generation, connection);
    assert_eq!(next(&first.attached, 1), Next::Detached { told: true });
    assert_eq!(next(&second.attached, 2), Next::Wait);
    // The connection that asks again has it still: it hears of no other.
    let third = from(2, 0);
    assert_eq!(next(&second.attached, 2), Next::Detached { told: false });
    // What the end of an earlier attachment does touches no later one.
    drop((first, second));
    assert_eq!(next(&third.attached, 2), Next::Send);
    let ended = third.attached.generation;
    drop(third);
    assert_eq!(process.next_for(ended, 2), Next::Detached { told: true });
}

#[tokio::test]
async fn an_attached_client_behind_its_window_stops_the_stream() {
    let process = process(&[OutputStream::Stdout]);
    let (outbox, mut parts) = lanes();
    assert_eq!(process.room_of(0), READ_CHUNK);
    let attached = attach(&process, &outbox, None).attached;
    assert_eq!(process.room_of(0), 16);
    process.push(0, Bytes::from(vec![1u8; 16]));
    assert_eq!(process.room_of(0), 0);
    assert!(process.held_back());
    assert_eq!(send(&process, &attached, &outbox).await, Sent::Output);
    assert_eq!(output(&mut parts), (OutputStream::Stdout, 0, 16));
    assert_eq!(process.room_of(0), 16);
    process.push(0, Bytes::from(vec![1u8; 16]));
    drop(attached);
    assert_eq!(process.room_of(0), READ_CHUNK);
    assert!(!process.held_back());
}

/// A stream goes as far as its client granted, a stream that waits holds no other back, and two
/// that have something go in turn. The exit follows the last byte.
#[tokio::test]
async fn output_goes_as_far_as_granted_and_the_streams_in_turn() {
    use OutputStream::{Stderr, Stdout};
    let process = process(&[Stdout, Stderr]);
    let (outbox, mut parts) = lanes();
    let attached = attach(&process, &outbox, Some(4)).attached;
    process.push(0, text("0123456789"));
    process.push(1, text("ab"));
    for expected in [(Stdout, 0, 4), (Stderr, 0, 2)] {
        assert_eq!(send(&process, &attached, &outbox).await, Sent::Output);
        assert_eq!(output(&mut parts), expected);
    }
    let next = || process.next_for(attached.generation, 1);
    assert_eq!(next(), Next::Wait);
    process.push(1, text("cdefgh"));
    process.state.lock().finished = Some(ExitInfo::ended(0));
    // What others grant, or for less, changes nothing.
    process.grant_output(2, Stdout, 100);
    process.grant_output(1, Stdout, 1);
    process.grant_output(1, Stdout, 7);
    for expected in [(Stdout, 4, 3), (Stderr, 2, 2)] {
        assert_eq!(send(&process, &attached, &outbox).await, Sent::Output);
        assert_eq!(output(&mut parts), expected);
    }
    // The process ended, and the client has not all of its output: no exit yet.
    assert_eq!(next(), Next::Wait);
    // It ended its side and grants no more: the rest goes to it.
    process.grant_all(1);
    for expected in [(Stdout, 7, 3), (Stderr, 4, 4)] {
        assert_eq!(send(&process, &attached, &outbox).await, Sent::Output);
        assert_eq!(output(&mut parts), expected);
    }
    assert_eq!(send(&process, &attached, &outbox).await, Sent::Last);
    assert!(matches!(control(&mut parts), GuestFrame::Exit(_)));
}

/// Once another connection has the process, no frame of it goes to the one before; that one is
/// told.
#[tokio::test]
async fn a_connection_that_lost_the_process_gets_nothing_more_but_the_word_of_it() {
    let process = process(&[OutputStream::Stdout]);
    let (outbox, mut parts) = lanes();
    let first = attach(&process, &outbox, None).attached;
    process.push(0, text("0123"));
    // Its task found something to send and has its place on the lane.
    let place = outbox.place_for(FRAME_DATA).await.unwrap();
    let (other, _other_parts) = lanes();
    let second = process.attach(Attach {
        connection: 2,
        outbox: &other,
        held: &[],
        window: None,
    });
    assert_eq!(process.send_next(first.generation, place), Sent::Nothing);
    forward(first, 1, outbox.clone()).await;
    let GuestFrame::Detached(told) = control(&mut parts) else {
        panic!("not told")
    };
    assert_eq!((told.kind, told.id), (WireProcessKind::Execution, 1));
    assert!(parts.queued().is_none());
    assert_eq!(second.output[0].to, 4);
}

#[tokio::test]
async fn a_record_that_is_forgotten_waits_for_the_client_that_reads_it() {
    let process = process(&[OutputStream::Stdout]);
    let (outbox, mut parts) = lanes();
    let attached = attach(&process, &outbox, None).attached;
    process.push(0, text("0123456789"));
    // Room for others takes nothing that the client has not read.
    assert_eq!(process.shrink_output(), 0);
    process.forgotten();
    assert_eq!(process.budgets.lingering.load(Ordering::Acquire), 1);
    assert_eq!(send(&process, &attached, &outbox).await, Sent::Output);
    assert_eq!(output(&mut parts), (OutputStream::Stdout, 0, 10));
    drop(attached);
    assert_eq!(process.budgets.lingering.load(Ordering::Acquire), 0);
    assert_eq!(process.budgets.output.used(), 0);
    // With too many of them, or nobody that reads, the output goes at once.
    let process = self::process(&[OutputStream::Stdout]);
    let _attached = attach(&process, &outbox, None).attached;
    process.push(0, text("0123456789"));
    let lingering = &process.budgets.lingering;
    lingering.store(LINGERING_MOST, Ordering::Release);
    process.forgotten();
    assert_eq!(process.budgets.output.used(), 0);
    assert_eq!(lingering.load(Ordering::Acquire), LINGERING_MOST);
}

#[tokio::test]
async fn the_exit_alone_takes_no_place_of_a_client() {
    let process = process(&[OutputStream::Stdout]);
    let (outbox, _parts) = lanes();
    let (watcher, mut told) = lanes();
    let attached = attach(&process, &outbox, None).attached;
    let watch = tokio::spawn(tell_exit(Arc::clone(&process), watcher));
    process.push(0, text("0123"));
    tokio::task::yield_now().await;
    assert_eq!(process.next_for(attached.generation, 1), Next::Send);
    assert!(told.queued().is_none());
    process.state.lock().finished = Some(ExitInfo::ended(0));
    process.life.ring();
    watch.await.unwrap();
    assert!(matches!(control(&mut told), GuestFrame::Exit(_)));
}

/// A leader that ended at once, which the platform saw ended for memory and whose time it counted.
struct EndedForMemory;

impl ProcessControl for EndedForMemory {
    fn signal(&self, _signal: Signal) -> std::io::Result<()> {
        Ok(())
    }

    fn resize(&self, _rows: u16, _columns: u16) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    fn exited(&self) -> BoxFuture<ExitInfo> {
        Box::pin(async { ExitInfo::ended(137) })
    }

    fn reap(&self) {}

    fn oom_killed(&self, ended: &ExitInfo) -> bool {
        ended.code == 137
    }

    fn cpu_time(&self) -> Option<Duration> {
        Some(Duration::from_micros(1250))
    }
}

#[tokio::test]
async fn the_exit_states_an_end_for_memory_and_the_time_used() {
    let process = Arc::new(Process::new(
        ProcessRef {
            kind: ProcessKind::Execution,
            id: 1,
        },
        None,
        0,
        &[],
        Box::new(EndedForMemory),
        Arc::new(budgets(8, 8)),
    ));
    let info = wait_exit(Arc::clone(&process), Drain::Whole).await;
    assert_eq!(info.code, 137);
    let GuestFrame::Exit(frame) = process.exit_frame(&info) else {
        panic!("not an execution's exit");
    };
    assert_eq!(frame.result.oom_killed, Some(true));
    assert_eq!(frame.result.cpu_time_us, Some(1250));
    assert!(!Inert.oom_killed(&info));
}

#[test]
fn an_oom_mark_holds_only_until_the_end_is_published() {
    let process = process(&[]);
    assert!(process.mark_oom_killed());
    process.state.lock().finished = Some(ExitInfo::ended(0));
    assert!(!process.mark_oom_killed());
    assert!(process.all_closed());
    assert!(format!("{process:?}").contains("pid: 10"));
}

/// With nothing left of the shared budget a ring holds its floor, and the client that has not read
/// it stops the stream.
#[tokio::test]
async fn an_empty_budget_stops_the_stream_and_drops_nothing_unread() {
    let process = process_with(
        &[OutputStream::Stdout],
        Budgets {
            output: ByteBudget::new(0),
            ..budgets(8, 8)
        },
    );
    let (outbox, mut parts) = lanes();
    let attached = attach(&process, &outbox, None).attached;
    let pieces = Box::new(Pieces { piece: 3, left: 50 });
    let asked = Arc::new(AtomicU64::new(0));
    let reclaimed = Arc::clone(&asked);
    let reader = tokio::spawn(pump(Arc::clone(&process), 0, pieces, move |need| {
        reclaimed.fetch_max(need, Ordering::AcqRel);
    }));
    let mut read = 0;
    while read < 50 {
        let next = tokio::time::timeout(Duration::from_secs(10), async {
            while process.next_for(attached.generation, 1) != Next::Send {
                tokio::task::yield_now().await;
            }
        });
        next.await.unwrap();
        // The reader goes on as far as it may while the client is slow.
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        assert!(process.state.lock().streams[0].ring.len() <= process.budgets.rings.floor);
        assert_eq!(send(&process, &attached, &outbox).await, Sent::Output);
        let (_, offset, len) = output(&mut parts);
        assert_eq!(offset, read, "a byte was dropped");
        read += len as u64;
    }
    reader.await.unwrap();
    assert_eq!(process.budgets.output.used(), 0);
    // It asked for what exited processes keep before it waited.
    assert!(asked.load(Ordering::Acquire) > 0);
}

/// An output of `left` bytes that gives at most `piece` of them to a read.
struct Pieces {
    piece: usize,
    left: usize,
}

impl tokio::io::AsyncRead for Pieces {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
        buffer: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let read = self.piece.min(self.left).min(buffer.remaining());
        buffer.put_slice(&vec![b'x'; read]);
        self.left -= read;
        std::task::Poll::Ready(Ok(()))
    }
}
