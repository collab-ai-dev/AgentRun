use std::collections::BTreeMap;
use std::sync::{PoisonError, RwLock};

use super::super::submit::{Positional, Submitter};
use super::super::tests::{Fixture, SIZE, base_byte, base_image};
use super::*;
use crate::engine::{
    DriveUpdate, EngineError, EngineOptions, FileRole, IoFactory, PositionalFactory, UpdateOutcome,
};

/// An operation that was pushed and did not run.
#[derive(Debug)]
struct Held {
    user: u64,
    io: Arc<dyn FileIo>,
    offset: u64,
    kind: OpKind,
    again: bool,
}

impl Held {
    fn segments(&self) -> usize {
        match self.kind {
            OpKind::Read(segments) | OpKind::Write(segments) => segments.count(),
            _ => 0,
        }
    }
}

/// What the test and the submitters of its engines share, one entry for each engine.
#[derive(Debug, Default)]
struct Script {
    engines: Vec<Lane>,
}

#[derive(Debug, Default)]
struct Lane {
    /// Pushed and not taken yet.
    fresh: Vec<Held>,
    /// Taken by an enter, to complete when the test says.
    taken: Vec<Held>,
    done: Vec<Completion>,
    timer: Option<u64>,
    /// The errno every enter fails with, 0 for none.
    refuse: i32,
    abandoned: bool,
    counts: SubmitCounts,
}

/// A submitter whose operations run when, and as, the test says.
#[derive(Clone, Debug, Default)]
struct Hand(Arc<RwLock<Script>>);

#[derive(Debug)]
struct HandSubmitter {
    hand: Hand,
    lane: usize,
}

impl Hand {
    fn with<T>(&self, lane: usize, f: impl FnOnce(&mut Lane) -> T) -> T {
        let mut script = self.0.write().unwrap_or_else(PoisonError::into_inner);
        f(&mut script.engines[lane])
    }

    /// The operations the kernel holds.
    fn taken(&self, lane: usize) -> usize {
        self.with(lane, |lane| lane.taken.len())
    }

    /// Runs the `at`-th operation the kernel holds.
    fn run(&self, lane: usize, at: usize) {
        self.with(lane, |lane| {
            let op = lane.taken.remove(at);
            let mut positional = Positional::default();
            // SAFETY: the engine keeps the operation's memory and file until it reaped the
            // completion that this makes.
            #[allow(unsafe_code)]
            unsafe {
                positional.push(Op {
                    user: op.user,
                    io: &op.io,
                    offset: op.offset,
                    kind: op.kind,
                    again: op.again,
                });
            }
            positional.reap(&mut lane.done);
        });
    }

    /// Ends the first operation the kernel holds with `result`, nothing of it done.
    fn answer(&self, lane: usize, result: io::Result<u64>) {
        self.with(lane, |lane| {
            let op = lane.taken.remove(0);
            lane.done.push(Completion {
                user: op.user,
                result,
            });
        });
    }

    fn fire_timer(&self, lane: usize) -> bool {
        self.with(lane, |lane| {
            let Some(user) = lane.timer.take() else {
                return false;
            };
            lane.done.push(Completion {
                user,
                result: Ok(0),
            });
            true
        })
    }
}

impl IoFactory for Hand {
    fn wrap(&self, file: std::fs::File, role: FileRole) -> Arc<dyn FileIo> {
        PositionalFactory.wrap(file, role)
    }

    fn submitter(&self) -> io::Result<Box<dyn Submitter>> {
        let mut script = self.0.write().unwrap_or_else(PoisonError::into_inner);
        script.engines.push(Lane::default());
        Ok(Box::new(HandSubmitter {
            hand: self.clone(),
            lane: script.engines.len() - 1,
        }))
    }
}

impl Submitter for HandSubmitter {
    #[allow(unsafe_code)]
    unsafe fn push(&mut self, op: Op<'_>) {
        let held = Held {
            user: op.user,
            io: Arc::clone(op.io),
            offset: op.offset,
            kind: op.kind,
            again: op.again,
        };
        self.hand.with(self.lane, |lane| lane.fresh.push(held));
    }

    fn push_timer(&mut self, user: u64, _after: Duration) {
        self.hand.with(self.lane, |lane| {
            assert!(lane.timer.is_none(), "two timers at once");
            lane.timer = Some(user);
        });
    }

    fn untaken(&self) -> usize {
        self.hand.with(self.lane, |lane| lane.fresh.len())
    }

    fn enter(&mut self, wait: Wait) -> io::Result<()> {
        self.hand.with(self.lane, |lane| {
            if lane.refuse != 0 {
                return Err(io::Error::from_raw_os_error(lane.refuse));
            }
            if !lane.fresh.is_empty() {
                lane.counts.enters += 1;
                lane.counts.operations += lane.fresh.len() as u64;
                lane.taken.append(&mut lane.fresh);
            }
            Ok(())
        })?;
        // Whoever waits gets the oldest operation done.
        if wait == Wait::One && self.hand.with(self.lane, |lane| lane.done.is_empty()) {
            if self.hand.taken(self.lane) > 0 {
                self.hand.run(self.lane, 0);
            } else {
                assert!(self.hand.fire_timer(self.lane), "a wait for nothing");
            }
        }
        Ok(())
    }

    fn abandon(&mut self) -> Vec<u64> {
        self.hand.with(self.lane, |lane| {
            lane.abandoned = true;
            lane.refuse = 0;
            lane.fresh.drain(..).map(|op| op.user).collect()
        })
    }

    fn reap(&mut self, into: &mut Vec<Completion>) {
        self.hand
            .with(self.lane, |lane| into.append(&mut lane.done));
    }

    fn counts(&self) -> SubmitCounts {
        self.hand.with(self.lane, |lane| lane.counts)
    }
}

/// The memory of the requests a test runs, which lives until the engine is gone.
#[derive(Default)]
struct Memory(BTreeMap<u64, Vec<u8>>);

impl Memory {
    fn segments(&mut self, id: u64, bytes: Vec<u8>, cuts: &[usize]) -> Vec<Segment> {
        let buffer = self.0.entry(id).or_insert(bytes);
        let mut segments = Vec::new();
        let mut rest = &mut buffer[..];
        for cut in cuts {
            let (part, left) = rest.split_at_mut((*cut).min(rest.len()));
            segments.push(Segment::new(part.as_mut_ptr(), part.len()));
            rest = left;
        }
        segments.push(Segment::new(rest.as_mut_ptr(), rest.len()));
        segments
    }

    #[allow(unsafe_code)]
    fn write(&mut self, engine: &mut CowEngine, id: u64, offset: u64, bytes: Vec<u8>) {
        let segments = self.segments(id, bytes, &[]);
        // SAFETY: the memory lives in `self`, which every test drops after its engine.
        let admission = unsafe { engine.enqueue_write(id, offset, segments) }.unwrap();
        assert_eq!(admission, Admission::Queued);
    }

    #[allow(unsafe_code)]
    fn read(&mut self, engine: &mut CowEngine, id: u64, offset: u64, len: usize) {
        let segments = self.segments(id, vec![0xEE; len], &[]);
        // SAFETY: as above.
        let admission = unsafe { engine.enqueue_read(id, offset, segments) }.unwrap();
        assert_eq!(admission, Admission::Queued);
    }
}

struct Bench {
    memory: Memory,
    hand: Hand,
    fixture: Fixture,
}

impl Bench {
    fn new() -> (Self, CowEngine) {
        Self::with(|_| {})
    }

    fn with(edit: impl FnOnce(&mut crate::delta::DeltaHeader)) -> (Self, CowEngine) {
        let fixture = Fixture::new(SIZE, edit);
        let hand = Hand::default();
        let options = EngineOptions {
            factory: Arc::new(hand.clone()),
            ..EngineOptions::default()
        };
        let engine = CowEngine::open(&fixture.path("drive"), options).unwrap();
        let bench = Bench {
            memory: Memory::default(),
            hand,
            fixture,
        };
        (bench, engine)
    }
}

fn block(byte: u8) -> Vec<u8> {
    vec![byte; B_LEN]
}

fn ids(engine: &mut CowEngine) -> Vec<u64> {
    std::iter::from_fn(|| engine.next_completion())
        .map(|finished| {
            finished.result.unwrap();
            finished.id
        })
        .collect()
}

/// The payload operations of a write where the platform records its blocks in the map besides.
const WRITE_OPS: usize = if RECORDS_DATA { 2 } else { 1 };

#[test]
fn everything_a_drain_started_enters_the_kernel_once() {
    let (mut bench, mut engine) = Bench::new();
    for id in 0..DEPTH as u64 {
        let at = id % (SIZE / B);
        bench.memory.read(&mut engine, id, at * B, B_LEN);
    }
    assert!(!engine.has_capacity());
    assert_eq!(engine.enqueue_flush(500).unwrap(), Admission::Full);
    assert_eq!(engine.submit_counts(), SubmitCounts::default());
    engine.dispatch();
    let counts = engine.submit_counts();
    assert_eq!((counts.enters, counts.operations), (1, DEPTH as u64));
    // They end in the kernel's order, not in the one they began in.
    bench.hand.run(0, DEPTH - 1);
    bench.hand.run(0, 3);
    assert_eq!(ids(&mut engine), [DEPTH as u64 - 1, 3]);
    assert!(engine.has_capacity());
    engine.drain(Drain::Finish);
    assert_eq!(ids(&mut engine).len(), DEPTH - 2);
    for (id, bytes) in &bench.memory.0 {
        assert_eq!(bytes, &block(base_byte(id % (SIZE / B))), "{id}");
    }
}

/// An ended request that nobody took keeps its place: a caller that takes none gets no more in.
#[test]
fn an_ended_request_counts_until_it_is_taken() {
    let (_bench, mut engine) = Bench::new();
    for id in 0..DEPTH as u64 {
        assert_eq!(engine.enqueue_flush(id).unwrap(), Admission::Queued);
    }
    engine.dispatch();
    assert!(engine.is_idle());
    assert!(!engine.has_capacity());
    assert_eq!(engine.next_completion().unwrap().id, 0);
    assert!(engine.has_capacity());
}

#[test]
fn a_request_waits_for_the_change_it_overlaps_and_so_does_what_came_after_it() {
    let (mut bench, mut engine) = Bench::new();
    let mut two = block(1);
    two.extend(block(2));
    bench.memory.write(&mut engine, 1, 4 * B, two);
    bench.memory.read(&mut engine, 2, 5 * B, B_LEN);
    bench.memory.read(&mut engine, 3, 20 * B, B_LEN);
    engine.dispatch();
    assert_eq!(bench.hand.taken(0), 1);
    for _ in 0..WRITE_OPS {
        bench.hand.run(0, 0);
        assert!(engine.poll());
    }
    // Both started, and the first reads what the write left.
    assert_eq!(bench.hand.taken(0), 2);
    engine.drain(Drain::Finish);
    assert_eq!(ids(&mut engine), [1, 2, 3]);
    assert_eq!(bench.memory.0[&2], block(2));
    assert_eq!(bench.memory.0[&3], block(base_byte(20)));
}

#[test]
fn a_change_waits_for_a_read_it_overlaps_and_reads_wait_for_no_read() {
    let (mut bench, mut engine) = Bench::new();
    bench.memory.read(&mut engine, 1, 4 * B, B_LEN);
    bench.memory.read(&mut engine, 2, 4 * B, B_LEN);
    bench.memory.write(&mut engine, 3, 4 * B, block(9));
    engine.dispatch();
    assert_eq!(bench.hand.taken(0), 2);
    bench.hand.run(0, 0);
    assert_eq!(ids(&mut engine), [1]);
    assert_eq!(bench.hand.taken(0), 1);
    bench.hand.run(0, 0);
    assert_eq!(ids(&mut engine), [2]);
    assert_eq!(bench.hand.taken(0), 1, "the write started");
    engine.drain(Drain::Finish);
    assert_eq!(bench.memory.0[&1], block(base_byte(4)));
    assert_eq!(bench.memory.0[&2], block(base_byte(4)));
}

#[test]
fn a_partial_write_is_two_reads_and_one_write_of_its_blocks() {
    let (mut bench, mut engine) = Bench::new();
    bench
        .memory
        .write(&mut engine, 1, 8 * B + 512, vec![7; 3 * B_LEN]);
    engine.dispatch();
    bench.hand.run(0, 0);
    engine.poll();
    bench.hand.run(0, 0);
    engine.poll();
    assert_eq!(bench.hand.taken(0), 1);
    let segments = bench.hand.with(0, |lane| lane.taken[0].segments());
    assert_eq!(segments, 3, "the head block, the guest's memory, the tail");
    engine.drain(Drain::Finish);
    assert_eq!(ids(&mut engine), [1]);
    let mut expected = base_image(SIZE);
    expected[8 * B_LEN + 512..11 * B_LEN + 512].fill(7);
    let mut disk = vec![0u8; SIZE as usize];
    engine.read(0, &mut disk).unwrap();
    assert_eq!(disk, expected);
}

#[test]
fn a_read_asks_once_for_each_run_that_one_owner_holds() {
    let (mut bench, mut engine) = Bench::new();
    engine.write(3 * B, &block(5)).unwrap();
    engine.discard(4 * B, B).unwrap();
    let before = engine.submit_counts().operations;
    bench.memory.read(&mut engine, 9, 0, 8 * B_LEN);
    engine.dispatch();
    engine.drain(Drain::Finish);
    assert_eq!(ids(&mut engine), [9]);
    // The base, the writer, nothing for the zero, the base.
    assert_eq!(engine.submit_counts().operations - before, 3);
    let mut expected = base_image(SIZE)[..8 * B_LEN].to_vec();
    expected[3 * B_LEN..4 * B_LEN].fill(5);
    expected[4 * B_LEN..5 * B_LEN].fill(0);
    assert_eq!(bench.memory.0[&9], expected);
}

/// What a request costs is how often it enters the kernel and with how many operations. A change
/// of one of these numbers is a decision, and it shows here.
#[test]
fn each_request_costs_the_operations_that_it_needs_and_no_more() {
    let (mut bench, mut engine) = Bench::new();
    let mut id = 0;
    let mut cost = |ask: &mut dyn FnMut(&mut Memory, &mut CowEngine, u64)| {
        id += 1;
        let before = engine.submit_counts();
        ask(&mut bench.memory, &mut engine, id);
        engine.dispatch();
        engine.drain(Drain::Finish);
        assert_eq!(ids(&mut engine), [id]);
        let after = engine.submit_counts();
        (
            after.enters - before.enters,
            after.operations - before.operations,
        )
    };
    let one = WRITE_OPS as u64;
    // 128 KiB of new blocks from 32 pages of the guest: one vectored write.
    #[allow(unsafe_code)]
    let mut scattered = |memory: &mut Memory, engine: &mut CowEngine, id: u64| {
        let segments = memory.segments(id, vec![3; 32 * B_LEN], &[B_LEN; 31]);
        // SAFETY: the memory lives in the bench, which is dropped after its engine.
        let admission = unsafe { engine.enqueue_write(id, 0, segments) }.unwrap();
        assert_eq!(admission, Admission::Queued);
    };
    assert_eq!(cost(&mut scattered), (one, one));
    // Over blocks that are the writer's already it costs no more.
    assert_eq!(cost(&mut scattered), (one, one));
    // A sector of a block of the base: the block is read, then written whole.
    let mut sector = |memory: &mut Memory, engine: &mut CowEngine, id: u64| {
        memory.write(engine, id, 40 * B + 512, vec![4; 512]);
    };
    assert_eq!(cost(&mut sector), (1 + one, 1 + one));
    // A zero of a block with data: its record, then the block's space given back.
    let mut zero = |_: &mut Memory, engine: &mut CowEngine, id: u64| {
        let admission = engine.enqueue_zero(id, 2 * B, B).unwrap();
        assert_eq!(admission, Admission::Queued);
    };
    assert_eq!(cost(&mut zero), (2, 2));
    // What reads as zero asks no file.
    let mut read = |memory: &mut Memory, engine: &mut CowEngine, id: u64| {
        memory.read(engine, id, 2 * B, B_LEN);
    };
    assert_eq!(cost(&mut read), (0, 0));
}

#[test]
fn a_short_operation_fails_its_request_alone() {
    let (mut bench, mut engine) = Bench::new();
    bench.memory.write(&mut engine, 1, 0, block(1));
    bench.memory.write(&mut engine, 2, B, block(2));
    engine.dispatch();
    bench.hand.answer(0, Ok(512));
    let failed = engine.next_completion().unwrap();
    assert_eq!(failed.id, 1);
    let error = failed.result.unwrap_err();
    assert!(
        matches!(
            error,
            EngineError::Short {
                expected: 4096,
                actual: 512,
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(engine.ownership(0), Ownership::Inherit);
    engine.drain(Drain::Finish);
    assert_eq!(ids(&mut engine), [2]);
    assert_eq!(engine.ownership(1), Ownership::Data);
    // Its payload may be allocated: a zero of the block punches though no block of it is data.
    let before = engine.submit_counts().operations;
    engine.discard(0, B).unwrap();
    assert_eq!(engine.submit_counts().operations - before, 2);
}

#[test]
fn an_operation_refused_for_now_is_asked_once_more_on_a_thread_of_the_kernel() {
    let again = || {
        Err(io::Error::from_raw_os_error(
            rustix::io::Errno::AGAIN.raw_os_error(),
        ))
    };
    let (mut bench, mut engine) = Bench::new();
    bench.memory.read(&mut engine, 1, 0, B_LEN);
    engine.dispatch();
    bench.hand.answer(0, again());
    assert!(engine.next_completion().is_none());
    assert!(bench.hand.with(0, |lane| lane.taken[0].again));
    bench.hand.run(0, 0);
    assert_eq!(ids(&mut engine), [1]);
    bench.memory.read(&mut engine, 2, 0, B_LEN);
    engine.dispatch();
    bench.hand.answer(0, again());
    assert!(engine.next_completion().is_none());
    bench.hand.answer(0, again());
    assert!(engine.next_completion().unwrap().result.is_err());
}

#[test]
fn the_queues_of_a_drive_change_one_block_in_turn() {
    let (mut bench, mut first) = Bench::new();
    let mut second = first.attach().unwrap();
    bench.memory.write(&mut first, 1, 512, vec![1; 512]);
    first.dispatch();
    bench.memory.write(&mut second, 2, 1024, vec![2; 512]);
    bench.memory.read(&mut second, 3, 9 * B, B_LEN);
    second.dispatch();
    // The block is held: the second engine armed its timer and started nothing.
    assert_eq!(bench.hand.taken(1), 0);
    assert!(bench.hand.fire_timer(1));
    assert!(second.next_completion().is_none());
    assert_eq!(bench.hand.taken(1), 0);
    first.drain(Drain::Finish);
    assert!(bench.hand.fire_timer(1));
    assert!(second.next_completion().is_none());
    assert_eq!(bench.hand.taken(1), 2);
    second.drain(Drain::Finish);
    let mut merged = block(base_byte(0));
    merged[512..1024].fill(1);
    merged[1024..1536].fill(2);
    let mut disk = block(0);
    first.next_completion().unwrap().result.unwrap();
    first.read(0, &mut disk).unwrap();
    assert_eq!(disk, merged);
}

/// The first zero owns the blocks at once and fails as it punches; the second one, answered
/// meanwhile, would leave the old bytes to a reopen.
#[test]
fn a_zero_waits_for_another_queue_s_zero_of_its_blocks() {
    let (bench, mut first) = Bench::new();
    first.write(0, &[7; 2 * B_LEN]).unwrap();
    let mut second = first.attach().unwrap();
    let _ = first.enqueue_zero(1, 0, 2 * B).unwrap();
    first.dispatch();
    let _ = second.enqueue_zero(2, 0, 2 * B).unwrap();
    second.dispatch();
    // The record is written, and the kernel holds the punch.
    bench.hand.run(0, 0);
    assert!(first.next_completion().is_none());
    assert_eq!(bench.hand.taken(0), 1);
    assert!(bench.hand.fire_timer(1));
    assert!(second.next_completion().is_none());
    assert_eq!(bench.hand.taken(1), 0);
    bench.hand.answer(0, Err(io::Error::from_raw_os_error(5)));
    first.next_completion().unwrap().result.unwrap_err();
    assert!(bench.hand.fire_timer(1));
    second.drain(Drain::Finish);
    assert_eq!(ids(&mut second), [2]);
    drop((first, second));
    assert_eq!(reopened(&bench.fixture)[..2 * B_LEN], [0; 2 * B_LEN]);
}

#[test]
fn a_reset_fails_what_waits_and_ends_what_runs() {
    let (mut bench, mut engine) = Bench::new();
    bench.memory.write(&mut engine, 1, 0, block(1));
    bench.memory.write(&mut engine, 2, 0, block(2));
    engine.dispatch();
    engine.drain(Drain::Discard);
    let ended: Vec<(u64, bool)> = std::iter::from_fn(|| engine.next_completion())
        .map(|finished| (finished.id, finished.result.is_ok()))
        .collect();
    assert_eq!(ended, [(2, false), (1, true)]);
    let mut disk = block(0);
    engine.read(0, &mut disk).unwrap();
    assert_eq!(disk, block(1));
}

#[test]
fn a_drain_with_a_bound_leaves_what_runs_running() {
    let (mut bench, mut engine) = Bench::new();
    bench.memory.write(&mut engine, 1, 0, block(1));
    engine.dispatch();
    assert!(!engine.drain_within(Duration::from_millis(5)));
    let refused = engine.join(&DriveUpdate::Seal).unwrap_err();
    assert!(matches!(refused, EngineError::Update { .. }), "{refused:?}");
    assert!(engine.attach().is_err());
    engine.drain(Drain::Finish);
    assert_eq!(ids(&mut engine), [1]);
    assert_eq!(
        engine.join(&DriveUpdate::Seal).unwrap(),
        UpdateOutcome::Applied
    );
}

#[test]
fn a_kernel_that_takes_nothing_for_now_is_asked_again() {
    let (mut bench, mut engine) = Bench::new();
    let refuse = |errno: i32| bench.hand.with(0, |lane| lane.refuse = errno);
    refuse(rustix::io::Errno::AGAIN.raw_os_error());
    bench.memory.write(&mut engine, 1, 0, block(1));
    engine.dispatch();
    assert!(engine.next_completion().is_none());
    assert!(!engine.is_fatal());
    refuse(0);
    assert!(engine.next_completion().is_none());
    assert_eq!(bench.hand.taken(0), 1);
    engine.drain(Drain::Finish);
    assert_eq!(ids(&mut engine), [1]);
}

#[test]
fn a_kernel_that_takes_nothing_at_all_ends_every_request_and_none_starts_again() {
    let (mut bench, mut engine) = Bench::new();
    bench.memory.write(&mut engine, 1, 0, block(1));
    engine.dispatch();
    bench.hand.with(0, |lane| {
        lane.refuse = rustix::io::Errno::BADF.raw_os_error();
    });
    bench.memory.write(&mut engine, 2, B, block(2));
    bench.memory.write(&mut engine, 3, 0, block(3));
    engine.dispatch();
    // What the kernel never took ended, then what waited; what it holds ends by itself.
    let ended: Vec<u64> = std::iter::from_fn(|| engine.jobs.ended.pop_front())
        .map(|finished| {
            assert!(finished.result.is_err());
            finished.id
        })
        .collect();
    assert_eq!(ended, [2, 3]);
    assert!(engine.is_fatal());
    assert!(engine.enqueue_flush(4).is_err());
    engine.drain(Drain::Finish);
    let ended: Vec<u64> = std::iter::from_fn(|| engine.next_completion())
        .map(|finished| finished.id)
        .collect();
    assert_eq!(ended, [1]);
    assert!(engine.join(&DriveUpdate::Seal).is_err());
}

#[test]
fn a_sync_flush_follows_what_started_and_its_failure_ends_the_drive() {
    let (mut bench, mut engine) = Bench::with(|header| header.flush_policy = FlushPolicy::Sync);
    bench.memory.write(&mut engine, 1, 0, block(1));
    assert_eq!(engine.enqueue_flush(2).unwrap(), Admission::Queued);
    bench.memory.read(&mut engine, 3, 9 * B, B_LEN);
    engine.dispatch();
    assert_eq!(bench.hand.taken(0), 1);
    for _ in 0..WRITE_OPS {
        bench.hand.run(0, 0);
        engine.poll();
    }
    assert_eq!(ids(&mut engine), [1]);
    assert_eq!(bench.hand.taken(0), 2, "the sync, and what came after it");
    bench.hand.answer(
        0,
        Err(io::Error::from_raw_os_error(
            rustix::io::Errno::IO.raw_os_error(),
        )),
    );
    let failed = engine.next_completion().unwrap();
    assert_eq!((failed.id, failed.result.is_err()), (2, true));
    assert!(engine.is_fatal());
    engine.drain(Drain::Finish);
    assert_eq!(ids(&mut engine), [3]);
    assert!(engine.enqueue_flush(4).is_err());
}

#[test]
fn a_flush_of_what_completed_runs_beside_other_requests() {
    let (mut bench, mut engine) = Bench::with(|header| header.flush_policy = FlushPolicy::Sync);
    bench.memory.write(&mut engine, 1, 0, block(1));
    engine.dispatch();
    engine.flush_completed().unwrap();
    assert!(!engine.is_idle());
    engine.drain(Drain::Finish);
    assert_eq!(ids(&mut engine), [1]);
}

#[test]
fn an_engine_that_only_joins_updates_has_no_submitter_of_its_own() {
    let fixture = Fixture::new(SIZE, |_| {});
    let hand = Hand::default();
    let options = EngineOptions {
        factory: Arc::new(hand.clone()),
        opener_serves: false,
        always_hold: true,
        ..EngineOptions::default()
    };
    let mut opener = CowEngine::open(&fixture.path("drive"), options).unwrap();
    let lanes = || hand.0.read().unwrap().engines.len();
    assert_eq!(lanes(), 0);
    let mut queue = opener.attach().unwrap();
    assert_eq!(lanes(), 1);
    queue.write(0, &block(3)).unwrap();
    assert_eq!(
        queue.join(&DriveUpdate::Seal).unwrap(),
        UpdateOutcome::Joined
    );
    assert_eq!(
        opener.join(&DriveUpdate::Seal).unwrap(),
        UpdateOutcome::Applied
    );
}

#[test]
fn a_request_that_is_waited_for_runs_alone() {
    let (mut bench, mut engine) = Bench::new();
    bench.memory.read(&mut engine, 1, 0, B_LEN);
    assert!(engine.flush().is_err());
    engine.dispatch();
    engine.drain(Drain::Finish);
    assert!(engine.flush().is_err(), "it would take the other's end");
    assert_eq!(ids(&mut engine), [1]);
    engine.flush().unwrap();
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// Random overlapping requests, whose operations end in any order, leave the disk as they would one
/// after another in the order they came, and each read gives what it would have given then. Answers
/// the disk.
fn as_one_after_another(seed: u64, engine: &mut CowEngine, complete: impl Fn(&mut Rng)) -> Vec<u8> {
    let mut rng = Rng(seed | 1);
    let mut memory = Memory::default();
    let mut model = vec![0u8; SIZE as usize];
    engine.read(0, &mut model).unwrap();
    let mut reads = Vec::new();
    let sectors = 40;
    let mut id = 0;
    for _ in 0..60 {
        for _ in 0..=rng.below(12) {
            id += 1;
            let offset = rng.below(sectors) * 512;
            let len = (1 + rng.below(24)) * 512;
            let range = offset as usize..(offset + len) as usize;
            // Memory that a guest cuts anywhere.
            let cuts: Vec<usize> = (0..rng.below(3))
                .map(|_| 1 + rng.below(len) as usize)
                .collect();
            let admission = match rng.below(5) {
                0 | 1 => {
                    let bytes: Vec<u8> = (0..len).map(|i| (id * 31 + i / 512) as u8).collect();
                    model[range].copy_from_slice(&bytes);
                    let segments = memory.segments(id, bytes, &cuts);
                    // SAFETY: the memory outlives the drain at the end of this function.
                    #[allow(unsafe_code)]
                    unsafe {
                        engine.enqueue_write(id, offset, segments)
                    }
                }
                2 => {
                    model[range].fill(0);
                    engine.enqueue_zero(id, offset, len)
                }
                _ => {
                    reads.push((id, model[range].to_vec()));
                    let segments = memory.segments(id, vec![0xEE; len as usize], &cuts);
                    // SAFETY: as above.
                    #[allow(unsafe_code)]
                    unsafe {
                        engine.enqueue_read(id, offset, segments)
                    }
                }
            };
            assert_eq!(admission.unwrap(), Admission::Queued);
        }
        engine.dispatch();
        while engine.jobs.held() > 64 || rng.below(3) == 0 {
            complete(&mut rng);
            while let Some(finished) = engine.next_completion() {
                finished.result.unwrap();
            }
            if engine.is_idle() {
                break;
            }
        }
    }
    engine.drain(Drain::Finish);
    while let Some(finished) = engine.next_completion() {
        finished.result.unwrap();
    }
    for (id, bytes) in reads {
        assert!(memory.0[&id] == bytes, "seed {seed}: read {id} differs");
    }
    let mut disk = vec![0u8; SIZE as usize];
    engine.read(0, &mut disk).unwrap();
    assert!(disk == model, "seed {seed}: the disk differs");
    disk
}

/// What the writer of `fixture` reads to who opens it next.
fn reopened(fixture: &Fixture) -> Vec<u8> {
    let mut disk = vec![0u8; SIZE as usize];
    CowEngine::open(&fixture.path("drive"), EngineOptions::default())
        .unwrap()
        .read(0, &mut disk)
        .unwrap();
    disk
}

#[test]
fn requests_that_overlap_come_out_as_if_one_ran_after_another() {
    for seed in 1..=40u64 {
        let (bench, mut engine) = Bench::with(|header| header.allocate_ahead = 3);
        let disk = as_one_after_another(seed * 0x9E37_79B9, &mut engine, |rng| {
            let taken = bench.hand.taken(0);
            if taken > 0 {
                bench.hand.run(0, rng.below(taken as u64) as usize);
            }
        });
        drop(engine);
        assert!(reopened(&bench.fixture) == disk, "seed {seed}");
    }
}

/// The same on a ring, whose operations end as the kernel likes.
#[cfg(target_os = "linux")]
#[test]
fn requests_that_overlap_on_a_ring_come_out_as_if_one_ran_after_another() {
    for seed in 1..=10u64 {
        let fixture = Fixture::new(SIZE, |header| header.allocate_ahead = 3);
        let options = EngineOptions {
            factory: Arc::new(crate::engine::uring::UringFactory),
            ..EngineOptions::default()
        };
        let mut engine = CowEngine::open(&fixture.path("drive"), options).unwrap();
        let disk = as_one_after_another(seed * 0x51_7CC1, &mut engine, |_| {});
        drop(engine);
        assert!(reopened(&fixture) == disk, "seed {seed}");
    }
}
