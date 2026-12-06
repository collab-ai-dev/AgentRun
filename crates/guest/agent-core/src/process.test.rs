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
    assert_eq!(process.room(0, budgets.rings), READ_CHUNK);
    let (_, _, _, generation) = process.attach(&[]);
    assert_eq!(process.room(0, budgets.rings), 16);
    process.push(0, Bytes::from(vec![1u8; 16]), &budgets);
    assert_eq!(process.room(0, budgets.rings), 0);
    assert!(process.held_back(budgets.rings));
    process.advance(generation, 0, 10);
    assert_eq!(process.room(0, budgets.rings), 10);
    process.detach(generation);
    assert_eq!(process.room(0, budgets.rings), READ_CHUNK);
    assert!(!process.held_back(budgets.rings));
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

    fn oom_killed(&self) -> bool {
        true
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
    let info = wait_exit(Arc::clone(&process), Arc::new(budgets(8, 8))).await;
    assert_eq!(info.code, 137);
    let GuestFrame::Exit(frame) = process.exit_frame(&info) else {
        panic!("not an execution's exit");
    };
    assert_eq!(frame.result.oom_killed, Some(true));
    assert!(!Inert.oom_killed());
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
