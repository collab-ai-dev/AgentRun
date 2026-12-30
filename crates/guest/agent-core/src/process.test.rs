use std::sync::atomic::AtomicU64;

use agentrun_agent_state::{ByteBudget, ProcessKind, ProcessRef, RingLimits};
use agentrun_guest_wire::operations::OutputStreamName;

use super::*;
use crate::platform::BoxFuture;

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

fn budgets(process_input: u64, all_input: u64) -> Budgets {
    Budgets {
        rings: RingLimits { floor: 4, max: 16 },
        output: ByteBudget::new(100),
        input: ByteBudget::new(all_input),
        process_input,
    }
}

fn process(streams: &[OutputStream]) -> Process {
    Process::new(
        ProcessRef {
            kind: ProcessKind::Execution,
            id: 1,
        },
        None,
        10,
        streams,
        Box::new(Inert),
    )
}

#[test]
fn input_is_bounded_by_the_process_and_by_every_process() {
    let process = process(&[OutputStream::Stdout]);
    let budgets = budgets(8, 5);
    assert_eq!(
        process.offer_input(0, Bytes::from_static(b"0123456789"), false, &budgets),
        InputResult::Short { accepted: 5 }
    );
    assert_eq!(budgets.input.used(), 5);
    assert_eq!(
        process.offer_input(5, Bytes::from_static(b"5"), false, &budgets),
        InputResult::Short { accepted: 5 }
    );
    assert_eq!(
        process.offer_input(9, Bytes::from_static(b"9"), false, &budgets),
        InputResult::Gap { accepted: 5 }
    );
    // The feeder took the queue: room again.
    process.fed(5, &budgets);
    assert_eq!(
        process.offer_input(5, Bytes::from_static(b"56"), true, &budgets),
        InputResult::Taken { accepted: 7 }
    );
    assert_eq!(
        process.offer_input(7, Bytes::from_static(b"x"), false, &budgets),
        InputResult::Closed { accepted: 7 }
    );
}

#[test]
fn processes_that_ask_at_once_are_never_promised_the_same_room() {
    const PROCESSES: usize = 4;
    const ROOM: u64 = 10;
    // Room for one frame and a half: whoever comes second finds less than it saw.
    let frame = Bytes::from_static(b"seven b");
    let rounds: Vec<(Budgets, AtomicU64)> = (0..2_000)
        .map(|_| (budgets(1 << 20, ROOM), AtomicU64::new(0)))
        .collect();
    let together = std::sync::Barrier::new(PROCESSES);
    std::thread::scope(|scope| {
        for _ in 0..PROCESSES {
            scope.spawn(|| {
                for (budgets, promised) in &rounds {
                    let process = process(&[OutputStream::Stdout]);
                    together.wait();
                    let result = process.offer_input(0, frame.clone(), false, budgets);
                    let (InputResult::Taken { accepted } | InputResult::Short { accepted }) =
                        result
                    else {
                        panic!("{result:?}");
                    };
                    // Every byte that was acknowledged is in the queue.
                    let state = process.state.lock();
                    let queued: usize = state.queue.iter().map(Bytes::len).sum();
                    assert_eq!((state.queued, queued as u64), (accepted, accepted));
                    promised.fetch_add(accepted, Ordering::AcqRel);
                }
            });
        }
    });
    for (budgets, promised) in &rounds {
        assert_eq!(promised.load(Ordering::Acquire), ROOM);
        assert_eq!(budgets.input.used(), ROOM);
    }
}

#[test]
fn a_frame_that_is_refused_holds_no_room() {
    let process = process(&[OutputStream::Stdout]);
    let budgets = budgets(8, 8);
    assert_eq!(
        process.offer_input(3, Bytes::from_static(b"gap"), false, &budgets),
        InputResult::Gap { accepted: 0 }
    );
    assert_eq!(
        process.offer_input(0, Bytes::from_static(b"ab"), true, &budgets),
        InputResult::Taken { accepted: 2 }
    );
    assert_eq!(
        process.offer_input(2, Bytes::from_static(b"cd"), false, &budgets),
        InputResult::Closed { accepted: 2 }
    );
    // Sent again, its bytes are known: no room is held for them.
    assert_eq!(
        process.offer_input(0, Bytes::from_static(b"ab"), true, &budgets),
        InputResult::Taken { accepted: 2 }
    );
    assert_eq!(budgets.input.used(), 2);
}

#[test]
fn an_attach_replays_from_the_offset_held_or_the_first_byte_kept() {
    let process = process(&[OutputStream::Stdout, OutputStream::Stderr]);
    let budgets = budgets(8, 8);
    process.push(0, Bytes::from_static(b"0123456789"), &budgets);
    let (replays, input, exit, first) = process.attach(&[StreamOffset {
        stream: OutputStreamName::Stdout,
        offset: 3,
    }]);
    assert_eq!(
        replays,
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
    assert_eq!((input, exit), (0, None));
    // A later attach takes over; an offset past the end is held at the end.
    let (replays, _, _, second) = process.attach(&[StreamOffset {
        stream: OutputStreamName::Stdout,
        offset: 99,
    }]);
    assert!(second > first);
    assert_eq!(replays[0].from, 10);
    assert!(matches!(process.next_for(first), Next::Detached));
    assert!(matches!(process.next_for(second), Next::Wait));
}

#[test]
fn an_attached_client_behind_its_window_stops_the_stream() {
    let process = process(&[OutputStream::Stdout]);
    let budgets = budgets(8, 8);
    assert_eq!(process.room(0, &budgets), READ_CHUNK);
    let (_, _, _, generation) = process.attach(&[]);
    assert_eq!(process.room(0, &budgets), 16);
    process.push(0, Bytes::from(vec![1u8; 16]), &budgets);
    assert_eq!(process.room(0, &budgets), 0);
    assert!(process.held_back(&budgets));
    process.advance(generation, 0, 10);
    assert_eq!(process.room(0, &budgets), 10);
    process.detach(generation);
    assert_eq!(process.room(0, &budgets), READ_CHUNK);
    assert!(!process.held_back(&budgets));
}

/// A leader that ended at once, which the platform saw ended for memory.
struct EndedForMemory;

impl ProcessControl for EndedForMemory {
    fn signal(&self, _signal: Signal) -> std::io::Result<()> {
        Ok(())
    }

    fn resize(&self, _rows: u16, _columns: u16) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    fn exited(&self) -> BoxFuture<ExitInfo> {
        Box::pin(async {
            ExitInfo {
                code: 137,
                setup_error: None,
            }
        })
    }

    fn reap(&self) {}

    fn oom_killed(&self, ended: &ExitInfo) -> bool {
        ended.code == 137
    }
}

#[tokio::test]
async fn a_leader_the_platform_saw_ended_for_memory_ends_oom_killed() {
    let process = Arc::new(Process::new(
        ProcessRef {
            kind: ProcessKind::Execution,
            id: 1,
        },
        None,
        0,
        &[],
        Box::new(EndedForMemory),
    ));
    let info = wait_exit(Arc::clone(&process), Arc::new(budgets(8, 8)), Drain::Whole).await;
    assert_eq!(info.code, 137);
    let GuestFrame::Exit(frame) = process.exit_frame(&info) else {
        panic!("not an execution's exit");
    };
    assert_eq!(frame.result.oom_killed, Some(true));
    assert!(!Inert.oom_killed(&info));
}

#[test]
fn an_oom_mark_holds_only_until_the_end_is_published() {
    let process = process(&[]);
    assert!(process.mark_oom_killed());
    process.state.lock().finished = Some(ExitInfo::default());
    assert!(!process.mark_oom_killed());
    assert!(process.all_closed());
    assert!(format!("{process:?}").contains("pid: 10"));
}

/// With nothing left of the shared budget a ring holds its floor, and the client that has not read
/// it stops the stream.
#[tokio::test]
async fn an_empty_budget_stops_the_stream_and_drops_nothing_unread() {
    let process = Arc::new(process(&[OutputStream::Stdout]));
    let budgets = Arc::new(Budgets {
        output: ByteBudget::new(0),
        ..budgets(8, 8)
    });
    let (_, _, _, generation) = process.attach(&[]);
    let output = Box::new(Pieces { piece: 3, left: 50 });
    let asked = Arc::new(AtomicU64::new(0));
    let reclaimed = Arc::clone(&asked);
    let reader = tokio::spawn(pump(
        Arc::clone(&process),
        0,
        output,
        Arc::clone(&budgets),
        move |need| {
            reclaimed.fetch_max(need, Ordering::AcqRel);
        },
    ));
    let mut read = 0;
    while read < 50 {
        let next = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                match process.next_for(generation) {
                    Next::Output { offset, data, .. } => break (offset, data.len() as u64),
                    _ => tokio::task::yield_now().await,
                }
            }
        });
        let (offset, len) = next.await.unwrap();
        assert_eq!(offset, read, "a byte was dropped");
        // The reader goes on as far as it may while the client is slow.
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        assert!(process.state.lock().streams[0].ring.len() <= budgets.rings.floor);
        read += len;
        process.advance(generation, 0, read);
    }
    reader.await.unwrap();
    assert_eq!(budgets.output.used(), 0);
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

/// A process that writes short lines fills its ring with short reads. They share the blocks they
/// were read into, so what the agent holds stays near what the ring counts.
#[tokio::test]
async fn short_reads_share_their_blocks() {
    const FLOOR: u64 = 64 << 10;
    for piece in [20, 80, 4_096, 20_000, 32_768] {
        let process = Arc::new(process(&[OutputStream::Stdout]));
        let budgets = Arc::new(Budgets {
            rings: RingLimits {
                floor: FLOOR,
                max: 4 * FLOOR,
            },
            output: ByteBudget::new(0),
            ..budgets(8, 8)
        });
        let output = Box::new(Pieces {
            piece,
            left: 200_000,
        });
        pump(Arc::clone(&process), 0, output, budgets, |_| {}).await;

        let state = process.state.lock();
        let ring = &state.streams[0].ring;
        assert_eq!((ring.end(), ring.len()), (200_000, FLOOR), "{piece}");
        // A chunk that does not begin where the one before it ends lies in another block.
        let (mut offset, mut end, mut blocks) = (ring.start(), None, 0);
        while let Some((_, chunk)) = ring.read(offset, usize::MAX) {
            let range = chunk.as_ptr_range();
            blocks += u64::from(end != Some(range.start));
            end = Some(range.end);
            offset += chunk.len() as u64;
        }
        assert!(blocks * READ_CHUNK <= 2 * FLOOR, "{piece}: {blocks} blocks");
    }
}
