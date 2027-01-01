//! The requests of one queue: up to 128 jobs, each a small state machine with at most one kernel
//! operation in flight. The parallelism is between jobs.
//!
//! An adapter puts each request it takes from the guest's queue into the engine
//! ([`CowEngine::enqueue_read`] and its siblings), which starts nothing; it dispatches the engine
//! once at the end of the drain ([`CowEngine::dispatch`]), which enters the kernel once for all of
//! them; and it takes what ended ([`CowEngine::next_completion`]) as the engine's descriptor
//! ([`CowEngine::notifier`]) becomes readable. It reads that descriptor before it takes the first
//! completion, never after the last.
//!
//! Requests start in the order they came. One that touches the blocks of a change that runs, and a
//! change that touches the blocks of anything that runs, waits; so does everything behind it, so
//! that small requests never pass a large one for ever. Who owns a block is asked as an operation
//! starts and never before: a request that waited behind a zero sees the zero. A block becomes
//! `data` once the write that made it so completed, and `zero` before the zero's first write.

use std::collections::VecDeque;
use std::io;
use std::ops::Range;
use std::os::fd::BorrowedFd;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use snafu::{IntoError, OptionExt, ensure};

use super::below::Source;
use super::error::{FatalSnafu, FileSnafu, IoSnafu, RequestSnafu, Result, SealedSnafu, ShortSnafu};
use super::io::FileIo;
use super::live::Hold;
use super::submit::{
    Completion, Cursor, Op, OpKind, Segment, Segments, SubmitCounts, Wait, refused_for_now,
};
use super::{B, B_LEN, CowEngine, From, Generation, Image, MAX_ZERO, SECTOR};
use crate::delta::{FlushPolicy, HEADER, Ownership, PayloadCache};
use crate::file::RECORDS_DATA;

/// The most requests an engine holds, ended ones that nobody took among them.
pub const DEPTH: usize = 128;
/// The most bytes one kernel operation moves.
const MAX_OPERATION: u64 = 1 << 30;
/// The completion of the timer a waiting change arms.
const TIMER: u64 = u64::MAX;
/// How long a kernel that takes no submission for now is asked again before the engine gives up.
const REFUSED_FOR: Duration = Duration::from_millis(100);
/// The edge buffers an engine keeps for its next partial requests.
const KEPT_EDGES: usize = 4;
/// The segments a job keeps room for between requests.
const KEPT_SEGMENTS: usize = 16;

/// The map bytes of a zero's blocks, written as they are: one `zero` byte per block.
static ZERO_RECORD: [u8; 32 << 10] = [Ownership::Zero.as_byte(); 32 << 10];
/// The map bytes of a data write's blocks where the map records data writes too.
static DATA_RECORD: [u8; 32 << 10] = [Ownership::Data.as_byte(); 32 << 10];

/// What the engine did with a request.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    /// It runs once the engine is dispatched.
    Queued,
    /// The engine holds [`DEPTH`] requests: the caller keeps this one until it took a completion.
    Full,
}

/// A request that ended.
#[derive(Debug)]
pub struct Finished {
    /// The name its caller gave it.
    pub id: u64,
    /// The bytes it moved.
    pub result: Result<u64>,
}

/// What a drain does with the requests that did not start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drain {
    /// They run to their end.
    Finish,
    /// They fail, and nothing of them runs.
    Discard,
}

/// What a request asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Read,
    Write,
    Zero,
    Flush,
}

/// What a job does next, once the operation it has in flight ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Allocate the next chunk its write starts.
    Allocate,
    /// Read the block the request begins in (0) or ends in (1) from who owns it.
    ReadEdge(usize),
    /// Put the request's bytes over that block.
    MergeEdge(usize),
    /// A zero's: write that block, record it where the allocation does not, and own it.
    WriteEdge(usize),
    RecordEdge(usize),
    OwnEdge(usize),
    /// Read the next run of one owner.
    Read,
    /// Write the next part of the blocks, then record them, then own them.
    Write,
    Record,
    Own,
    /// Own the whole blocks of a zero, then record them, then give their payload back where it may
    /// be allocated.
    Zero,
    RecordZero {
        punch: bool,
    },
    Sync,
    End,
}

/// The file an operation runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Writer,
    WriterDirect,
    Layer(usize),
    Base,
}

/// The operation of a job in flight.
#[derive(Clone, Copy, Debug)]
struct Asked {
    target: Target,
    offset: u64,
    kind: OpKind,
    /// The bytes it moves when whole.
    expected: u64,
    what: &'static str,
    /// It answered `EAGAIN` once.
    again: bool,
    /// Its failure is no failure of the request: the chunks allocated ahead.
    ignored: bool,
}

impl Asked {
    fn new(what: &'static str, target: Target, offset: u64, kind: OpKind, expected: u64) -> Self {
        Asked {
            target,
            offset,
            kind,
            expected,
            what,
            again: false,
            ignored: false,
        }
    }

    /// Whether the operation did what was asked.
    fn check(&self, result: io::Result<u64>) -> Result<()> {
        match result {
            _ if self.ignored => Ok(()),
            Ok(actual) => {
                ensure!(
                    actual == self.expected,
                    ShortSnafu {
                        op: self.what,
                        expected: self.expected,
                        actual,
                    }
                );
                Ok(())
            }
            Err(error) => Err(IoSnafu { op: self.what }.into_error(error)),
        }
    }
}

/// What a step came to.
enum Step {
    /// The job goes on to its next phase.
    On,
    /// The job waits for this operation.
    Ask(Asked),
    /// The request ended.
    Done,
}

/// The two blocks a partial request begins and ends in, aligned for direct I/O.
#[derive(Debug)]
struct Edges {
    bytes: Box<[u8]>,
    from: usize,
}

impl Edges {
    fn new() -> Self {
        let bytes = vec![0u8; 3 * B_LEN].into_boxed_slice();
        let from = bytes.as_ptr().align_offset(B_LEN).min(B_LEN);
        Edges { bytes, from }
    }

    fn block(&mut self, edge: usize) -> &mut [u8] {
        let from = self.from + edge * B_LEN;
        &mut self.bytes[from..from + B_LEN]
    }

    fn segment(&mut self, edge: usize) -> Segment {
        let block = self.block(edge);
        Segment::new(block.as_mut_ptr(), block.len())
    }
}

/// One request.
#[derive(Debug)]
struct Job {
    id: u64,
    kind: Kind,
    offset: u64,
    len: u64,
    /// The blocks the request touches: the unit of ordering and of holds.
    blocks: Range<u64>,
    /// The memory it moves: the guest's, and for a partial write its merged edges around it.
    segments: Vec<Segment>,
    /// How far the segments were used.
    cursor: Cursor,
    /// The segments of the operation in flight, where they are not all of `segments`.
    run: Vec<Segment>,
    /// The disk bytes left to read or write; the blocks left to record.
    left: Range<u64>,
    phase: Phase,
    asked: Option<Asked>,
    /// There while a request that covers a block in part runs.
    edges: Option<Edges>,
    /// The chunks to allocate ahead, in blocks.
    ahead: [Option<Range<u64>>; 2],
    held: Option<Hold>,
}

impl Job {
    fn new() -> Self {
        Job {
            id: 0,
            kind: Kind::Flush,
            offset: 0,
            len: 0,
            blocks: 0..0,
            segments: Vec::new(),
            cursor: Cursor::default(),
            run: Vec::new(),
            left: 0..0,
            phase: Phase::End,
            asked: None,
            edges: None,
            ahead: [None, None],
            held: None,
        }
    }

    fn end(&self) -> u64 {
        self.offset + self.len
    }

    /// Whether it changes blocks.
    fn changes(&self) -> bool {
        matches!(self.kind, Kind::Write | Kind::Zero) && self.len > 0
    }

    /// Whether it changes a block in part.
    fn is_partial(&self) -> bool {
        self.changes() && !(self.offset.is_multiple_of(B) && self.end().is_multiple_of(B))
    }

    /// The block the request begins in (0) and the one it ends in (1), where it covers it only in
    /// part; one block that holds both ends is the first.
    fn edge(&self, edge: usize) -> Option<u64> {
        let head = (!self.offset.is_multiple_of(B)).then_some(self.blocks.start);
        if edge == 0 {
            return head;
        }
        (!self.end().is_multiple_of(B))
            .then(|| self.blocks.end - 1)
            .filter(|tail| Some(*tail) != head)
    }

    /// The blocks the request covers whole.
    fn whole(&self) -> Range<u64> {
        let first = self.blocks.start + u64::from(self.edge(0).is_some());
        let last = self.blocks.end - u64::from(self.edge(1).is_some());
        first..last.max(first)
    }

    /// Takes the next step.
    fn step(&mut self, generation: &Generation, image: &Image) -> Result<Step> {
        match self.phase {
            Phase::Allocate => {
                if let Some(blocks) = self.ahead.iter_mut().find_map(Option::take) {
                    let len = (blocks.end - blocks.start) * B;
                    let offset = generation.layout.payload_offset + blocks.start * B;
                    // A failed allocation is ignored: the write allocates its own blocks.
                    return Ok(Step::Ask(Asked {
                        ignored: true,
                        ..Asked::new(
                            "allocate ahead in the writer's payload",
                            Target::Writer,
                            offset,
                            OpKind::Allocate { len },
                            0,
                        )
                    }));
                }
                self.phase = if self.is_partial() {
                    Phase::ReadEdge(0)
                } else {
                    Phase::Write
                };
            }
            Phase::ReadEdge(edge) => {
                let Some(block) = self.edge(edge) else {
                    self.phase = self.after_edge(edge);
                    return Ok(Step::On);
                };
                self.phase = Phase::MergeEdge(edge);
                let from = generation.from(block)?;
                let edges = self.edges.get_or_insert_with(Edges::new);
                if from == From::Below(Source::Zero) {
                    edges.block(edge).fill(0);
                    return Ok(Step::On);
                }
                self.run.clear();
                self.run.push(edges.segment(edge));
                let (target, offset, what) = generation.place(from, block * B, &self.run)?;
                return Ok(Step::Ask(Asked::new(
                    what,
                    target,
                    offset,
                    OpKind::Read(Segments::of(&self.run)),
                    B,
                )));
            }
            Phase::MergeEdge(edge) => {
                self.merge(edge);
                self.phase = if self.kind == Kind::Zero {
                    Phase::WriteEdge(edge)
                } else {
                    self.after_edge(edge)
                };
            }
            Phase::WriteEdge(edge) => {
                self.phase = Phase::RecordEdge(edge);
                if let (Some(block), Some(edges)) = (self.edge(edge), self.edges.as_mut()) {
                    self.run.clear();
                    self.run.push(edges.segment(edge));
                    return Ok(Step::Ask(generation.write(&self.run, block * B, B)));
                }
            }
            Phase::RecordEdge(edge) => {
                self.phase = Phase::OwnEdge(edge);
                if RECORDS_DATA && let Some(block) = self.edge(edge) {
                    self.left = block..block + 1;
                    return Ok(self.record(&DATA_RECORD, "record a write in the writer's map"));
                }
            }
            Phase::OwnEdge(edge) => {
                if let Some(block) = self.edge(edge) {
                    generation.map.set(block..block + 1, Ownership::Data);
                }
                self.phase = self.after_edge(edge);
            }
            Phase::Read => return self.read(generation),
            Phase::Write => {
                if self.left.is_empty() {
                    self.left = self.blocks.clone();
                    self.phase = Phase::Record;
                    return Ok(Step::On);
                }
                let at = self.left.start;
                let len = (self.left.end - at).min(MAX_OPERATION);
                let (parts, taken) = self.cursor.take(&self.segments, len, &mut self.run);
                ensure!(
                    taken > 0,
                    RequestSnafu {
                        reason: "the request names less memory than its length",
                    }
                );
                self.left.start += taken;
                return Ok(Step::Ask(generation.write(parts, at, taken)));
            }
            Phase::Record => {
                if RECORDS_DATA && !self.left.is_empty() {
                    return Ok(self.record(&DATA_RECORD, "record a write in the writer's map"));
                }
                self.phase = Phase::Own;
            }
            Phase::Own => {
                generation.map.set(self.blocks.clone(), Ownership::Data);
                return Ok(Step::Done);
            }
            Phase::Zero => {
                let blocks = self.whole();
                let failed_before = image.stray.load(Ordering::Acquire);
                if blocks.is_empty()
                    || (!failed_before && generation.map.all_are(blocks.clone(), Ownership::Zero))
                {
                    return Ok(Step::Done);
                }
                let had_data = generation.map.set(blocks.clone(), Ownership::Zero);
                self.left = blocks;
                self.phase = Phase::RecordZero {
                    punch: had_data || failed_before,
                };
            }
            Phase::RecordZero { punch } => {
                if !self.left.is_empty() {
                    return Ok(self.record(&ZERO_RECORD, "record a zero in the writer's map"));
                }
                self.phase = Phase::End;
                if punch {
                    let blocks = self.whole();
                    return Ok(Step::Ask(Asked::new(
                        "punch the writer's payload",
                        Target::Writer,
                        generation.layout.payload_offset + blocks.start * B,
                        OpKind::Punch {
                            len: (blocks.end - blocks.start) * B,
                        },
                        0,
                    )));
                }
            }
            Phase::Sync => {
                self.phase = Phase::End;
                return Ok(Step::Ask(Asked::new(
                    "sync the writer",
                    Target::Writer,
                    0,
                    OpKind::Sync,
                    0,
                )));
            }
            Phase::End => return Ok(Step::Done),
        }
        Ok(Step::On)
    }

    /// What follows the edge `edge`: the other one, then the blocks between them.
    fn after_edge(&mut self, edge: usize) -> Phase {
        if edge == 0 {
            return Phase::ReadEdge(1);
        }
        if self.kind == Kind::Zero {
            return Phase::Zero;
        }
        self.compose();
        Phase::Write
    }

    /// The next run of blocks that one owner holds, read at once.
    #[allow(unsafe_code)]
    fn read(&mut self, generation: &Generation) -> Result<Step> {
        while !self.left.is_empty() {
            let at = self.left.start;
            let limit = self.left.end.min(at.saturating_add(MAX_OPERATION));
            let (from, end) = generation.whole_run(at / B, limit.div_ceil(B))?;
            let len = (end * B).min(limit) - at;
            if from == From::Below(Source::Zero) {
                // SAFETY: the caller of `enqueue_read` keeps the memory of the segments valid until
                // the request ended.
                unsafe { self.cursor.zero(&self.segments, len) };
                self.left.start += len;
                continue;
            }
            let (parts, taken) = self.cursor.take(&self.segments, len, &mut self.run);
            ensure!(
                taken > 0,
                RequestSnafu {
                    reason: "the request names less memory than its length",
                }
            );
            let (target, offset, what) = generation.place(from, at, parts)?;
            let kind = OpKind::Read(Segments::of(parts));
            self.left.start += taken;
            return Ok(Step::Ask(Asked::new(what, target, offset, kind, taken)));
        }
        Ok(Step::Done)
    }

    /// Writes `record`'s byte as the map byte of the blocks left, never a whole map page: two
    /// queues' records in one page lose nothing of each other.
    fn record(&mut self, record: &'static [u8], what: &'static str) -> Step {
        let n = (self.left.end - self.left.start).min(record.len() as u64);
        self.run.clear();
        // The engine only writes from it.
        self.run
            .push(Segment::new(record.as_ptr().cast_mut(), n as usize));
        let offset = HEADER + self.left.start;
        self.left.start += n;
        Step::Ask(Asked::new(
            what,
            Target::Writer,
            offset,
            OpKind::Write(Segments::of(&self.run)),
            n,
        ))
    }

    /// Puts the request's bytes over the edge block, whose bytes the edge buffer holds.
    #[allow(unsafe_code)]
    fn merge(&mut self, edge: usize) {
        let Some(block) = self.edge(edge) else {
            return;
        };
        let covered = self.offset.max(block * B)..self.end().min((block + 1) * B);
        let Some(edges) = self.edges.as_mut() else {
            return;
        };
        let into = &mut edges.block(edge)
            [(covered.start - block * B) as usize..(covered.end - block * B) as usize];
        if self.kind == Kind::Zero {
            into.fill(0);
            return;
        }
        let mut cursor = Cursor::default();
        cursor.skip(&self.segments, covered.start - self.offset);
        // SAFETY: the caller of `enqueue_write` keeps the memory of the segments valid until the
        // request ended, and the edge buffer is the engine's own.
        unsafe { cursor.copy(&self.segments, into) };
    }

    /// Makes the segments of a partial write those of its blocks: the merged head, the guest's
    /// memory between the edges, the merged tail. One write then takes them all.
    fn compose(&mut self) {
        let whole = self.whole();
        let (head, tail) = (self.edge(0), self.edge(1));
        let mut composed = Vec::with_capacity(self.segments.len() + 2);
        if let (Some(_), Some(edges)) = (head, self.edges.as_mut()) {
            composed.push(edges.segment(0));
        }
        let mut left = (whole.end - whole.start) * B;
        if left > 0 {
            let mut cursor = Cursor::default();
            cursor.skip(&self.segments, whole.start * B - self.offset);
            while left > 0 {
                let (parts, taken) = cursor.take(&self.segments, left, &mut self.run);
                if taken == 0 {
                    break;
                }
                composed.extend_from_slice(parts);
                left -= taken;
            }
        }
        if let (Some(_), Some(edges)) = (tail, self.edges.as_mut()) {
            composed.push(edges.segment(1));
        }
        self.segments = composed;
        self.cursor = Cursor::default();
        self.left = self.blocks.start * B..self.blocks.end * B;
    }
}

impl Generation {
    /// Where a transfer of `segments` at disk offset `at` runs, all of it owned by `from`: the file,
    /// the offset in it, and what it is called.
    fn place(
        &self,
        from: From,
        at: u64,
        segments: &[Segment],
    ) -> Result<(Target, u64, &'static str)> {
        Ok(match from {
            From::Writer => {
                let offset = self.layout.payload_offset + at;
                let target = self.payload_target(segments, offset);
                (target, offset, "read the writer's payload")
            }
            From::Below(Source::Layer(i)) => {
                let layer = self.below.layers().get(i).context(FileSnafu {
                    reason: "a block's owner is past the chain",
                })?;
                (
                    Target::Layer(i),
                    layer.offset_of(at)?,
                    "read a sealed delta",
                )
            }
            // An owned zero is no transfer: its caller fills the memory.
            From::Below(Source::Base | Source::Zero) => (Target::Base, at, "read the base"),
        })
    }

    /// The write of `segments`, `len` bytes, to the payload at disk offset `at`.
    fn write(&self, segments: &[Segment], at: u64, len: u64) -> Asked {
        let offset = self.layout.payload_offset + at;
        Asked::new(
            "write the writer's payload",
            self.payload_target(segments, offset),
            offset,
            OpKind::Write(Segments::of(segments)),
            len,
        )
    }

    /// The writer's descriptor for a transfer of `segments` at file offset `offset`: the direct one
    /// where all of it meets its alignment.
    fn payload_target(&self, segments: &[Segment], offset: u64) -> Target {
        match &self.writer.direct {
            Some((_, align))
                if offset.is_multiple_of(align.offset)
                    && segments.iter().all(|segment| {
                        (segment.len() as u64).is_multiple_of(align.offset)
                            && (segment.base() as usize as u64).is_multiple_of(align.memory)
                    }) =>
            {
                Target::WriterDirect
            }
            _ => Target::Writer,
        }
    }

    fn file(&self, target: Target) -> &Arc<dyn FileIo> {
        match target {
            Target::Writer => &self.writer.io,
            // An operation is only asked of a file that is there.
            Target::WriterDirect => self
                .writer
                .direct
                .as_ref()
                .map_or(&self.writer.io, |(io, _)| io),
            Target::Layer(i) => self
                .below
                .layers()
                .get(i)
                .map_or(self.below.base(), |layer| &layer.io),
            Target::Base => self.below.base(),
        }
    }
}

/// The jobs of one engine.
#[derive(Debug, Default)]
pub(super) struct Jobs {
    /// Grows with the requests held at once.
    slots: Vec<Job>,
    free: Vec<u8>,
    /// In arrival order.
    waiting: VecDeque<u8>,
    /// One bit for each job that started, and for each of them that changes blocks.
    started: u128,
    changing: u128,
    ended: VecDeque<Finished>,
    /// Operations given to the submitter whose completion was not reaped, the timer left out.
    asked: usize,
    /// The timer is armed.
    timer: bool,
    /// Since when the kernel takes no submission.
    refused: Option<Instant>,
    /// The kernel took no submission for too long: the engine starts nothing any more.
    pub(super) broken: bool,
    reaped: Vec<Completion>,
    edges: Vec<Edges>,
}

impl Jobs {
    fn held(&self) -> usize {
        self.slots.len() - self.free.len() + self.ended.len()
    }

    /// Whether no request waits or runs.
    pub(super) fn idle(&self) -> bool {
        self.waiting.is_empty() && self.started == 0
    }

    /// Whether the job in `slot` waits for one that runs.
    fn blocked(&self, slot: u8, flushes: FlushPolicy) -> bool {
        let job = &self.slots[usize::from(slot)];
        let mut among = match job.kind {
            Kind::Flush => return flushes == FlushPolicy::Sync && self.started != 0,
            Kind::Read => self.changing,
            Kind::Write | Kind::Zero => self.started,
        };
        while among != 0 {
            let other = &self.slots[among.trailing_zeros() as usize];
            if other.blocks.start < job.blocks.end && job.blocks.start < other.blocks.end {
                return true;
            }
            among &= among - 1;
        }
        false
    }
}

impl CowEngine {
    /// Puts a read of `segments` at `offset` in the queue, to be known as `id`.
    ///
    /// # Safety
    ///
    /// The memory of `segments` stays valid for writes until the request ended
    /// ([`CowEngine::next_completion`]) or the engine was dropped, and nothing of this process
    /// borrows it meanwhile. The guest may use it as it likes.
    #[allow(unsafe_code)]
    pub unsafe fn enqueue_read(
        &mut self,
        id: u64,
        offset: u64,
        segments: impl IntoIterator<Item = Segment>,
    ) -> Result<Admission> {
        self.admit(id, Kind::Read, offset, None, segments)
    }

    /// Puts a write of `segments` at `offset` in the queue, to be known as `id`.
    ///
    /// # Safety
    ///
    /// The memory of `segments` stays valid for reads until the request ended
    /// ([`CowEngine::next_completion`]) or the engine was dropped. The guest may use it as it likes.
    #[allow(unsafe_code)]
    pub unsafe fn enqueue_write(
        &mut self,
        id: u64,
        offset: u64,
        segments: impl IntoIterator<Item = Segment>,
    ) -> Result<Admission> {
        self.admit(id, Kind::Write, offset, None, segments)
    }

    /// Puts an owned zero of `len` bytes at `offset` in the queue, for a discard or a write of
    /// zeros, to be known as `id`.
    pub fn enqueue_zero(&mut self, id: u64, offset: u64, len: u64) -> Result<Admission> {
        self.admit(id, Kind::Zero, offset, Some(len), [])
    }

    /// Puts a flush in the queue, to be known as `id`.
    pub fn enqueue_flush(&mut self, id: u64) -> Result<Admission> {
        self.admit(id, Kind::Flush, 0, Some(0), [])
    }

    /// Checks a request and queues it; `len` is that of its segments where none is given.
    fn admit(
        &mut self,
        id: u64,
        kind: Kind,
        offset: u64,
        len: Option<u64>,
        segments: impl IntoIterator<Item = Segment>,
    ) -> Result<Admission> {
        // An engine that joined an update serves what the update left.
        self.leave();
        ensure!(!self.is_fatal(), FatalSnafu);
        if !self.has_capacity() {
            return Ok(Admission::Full);
        }
        let slot = self.jobs.free.pop().unwrap_or_else(|| {
            self.jobs.slots.push(Job::new());
            // Below `DEPTH`: the engine has capacity.
            (self.jobs.slots.len() - 1) as u8
        });
        let job = &mut self.jobs.slots[usize::from(slot)];
        job.segments.clear();
        job.segments.extend(segments);
        job.id = id;
        job.kind = kind;
        job.offset = offset;
        job.len = len.unwrap_or_else(|| job.segments.iter().map(|s| s.len() as u64).sum());
        let (len, changes) = (job.len, job.changes());
        if let Err(error) = self.check_request(kind, offset, len, changes) {
            self.jobs.free.push(slot);
            return Err(error);
        }
        let job = &mut self.jobs.slots[usize::from(slot)];
        job.blocks = if len == 0 {
            0..0
        } else {
            offset / B..(offset + len).div_ceil(B)
        };
        job.cursor = Cursor::default();
        job.left = offset..offset + len;
        self.jobs.waiting.push_back(slot);
        Ok(Admission::Queued)
    }

    fn check_request(&self, kind: Kind, offset: u64, len: u64, changes: bool) -> Result<()> {
        ensure!(
            offset.is_multiple_of(SECTOR) && len.is_multiple_of(SECTOR),
            RequestSnafu {
                reason: "the offset and the length are not multiples of 512 bytes",
            }
        );
        ensure!(
            offset
                .checked_add(len)
                .is_some_and(|end| end <= self.size()),
            RequestSnafu {
                reason: "the request ends past the disk",
            }
        );
        ensure!(
            kind != Kind::Zero || len <= MAX_ZERO,
            RequestSnafu {
                reason: "a discard or write-zeroes request is at most 128 MiB",
            }
        );
        if changes {
            ensure!(!self.is_sealed(), SealedSnafu);
            self.image.gate.mark_mutated();
        }
        Ok(())
    }

    /// Whether the engine takes another request.
    pub fn has_capacity(&self) -> bool {
        self.jobs.held() < DEPTH
    }

    /// Whether no request waits or runs; ended ones may wait to be taken.
    pub fn is_idle(&self) -> bool {
        self.jobs.idle()
    }

    /// Whether it holds no request at all, not even one that ended.
    pub(super) fn holds_nothing(&self) -> bool {
        self.jobs.held() == 0
    }

    /// The descriptor that becomes readable once a request may have ended; none for an engine whose
    /// operations run where they are asked. The caller reads it, before the first
    /// [`CowEngine::next_completion`] of each wake.
    pub fn notifier(&self) -> Option<BorrowedFd<'_>> {
        self.io.notifier()
    }

    /// How often the engine entered the kernel for its requests, and with how many operations.
    pub fn submit_counts(&self) -> SubmitCounts {
        self.io.counts()
    }

    /// Starts every queued request that may start, with one kernel entry.
    pub fn dispatch(&mut self) {
        self.pump();
        self.enter(Wait::No);
        self.announce();
    }

    /// The next request that ended, in the order they did; none where nothing ended.
    pub fn next_completion(&mut self) -> Option<Finished> {
        loop {
            if let Some(finished) = self.jobs.ended.pop_front() {
                return Some(finished);
            }
            if !self.poll() {
                return None;
            }
        }
    }

    /// Waits until every request ended. One that runs always ends by itself; one that did not start
    /// may wait for blocks that another queue of the drive holds, so whoever drains the queues of a
    /// drive one after another on one thread discards what waits.
    pub fn drain(&mut self, waiting: Drain) {
        if waiting == Drain::Discard {
            while let Some(slot) = self.jobs.waiting.pop_front() {
                let refused = RequestSnafu {
                    reason: "the drive was reset before the request started",
                };
                self.finish(slot, refused.fail());
            }
        }
        self.drain_until(None);
    }

    /// Waits at most `wait` until every request ended, and answers whether they did. What did not
    /// goes on: nothing is cancelled.
    pub fn drain_within(&mut self, wait: Duration) -> bool {
        self.drain_until(Some(Instant::now() + wait))
    }

    fn drain_until(&mut self, until: Option<Instant>) -> bool {
        let drained = loop {
            if self.poll() {
                continue;
            }
            if self.jobs.idle() {
                break true;
            }
            let left = until.map(|until| until.saturating_duration_since(Instant::now()));
            match left {
                None => self.enter(Wait::One),
                Some(Duration::ZERO) => break false,
                Some(left) => self.enter(Wait::OneWithin(left)),
            }
        };
        self.announce();
        drained
    }

    /// Waits for the one request that the engine holds.
    pub(super) fn wait_for_one(&mut self) -> Result<u64> {
        self.pump();
        self.enter(Wait::No);
        loop {
            if let Some(finished) = self.next_completion() {
                return finished.result;
            }
            self.enter(Wait::One);
        }
    }

    /// Wakes the caller's event loop where a request ended that it may not take before it waits.
    fn announce(&self) {
        if !self.jobs.ended.is_empty() {
            self.io.signal();
        }
    }

    /// Takes what the kernel completed, advances those jobs and starts what waited for them;
    /// answers whether anything had completed.
    fn poll(&mut self) -> bool {
        let mut reaped = std::mem::take(&mut self.jobs.reaped);
        self.io.reap(&mut reaped);
        let any = !reaped.is_empty();
        for Completion { user, result } in reaped.drain(..) {
            if user == TIMER {
                self.jobs.timer = false;
            } else {
                self.jobs.asked = self.jobs.asked.saturating_sub(1);
                // An operation's user is its job's slot.
                self.completed(user as u8, result);
            }
        }
        self.jobs.reaped = reaped;
        if any || self.io.untaken() > 0 {
            self.pump();
            self.enter(Wait::No);
        }
        any
    }

    /// Starts the jobs at the front of the queue until one must wait.
    fn pump(&mut self) {
        let flushes = self.generation.writer.header.flush_policy;
        while let Some(&slot) = self.jobs.waiting.front() {
            if self.is_fatal() {
                self.jobs.waiting.pop_front();
                self.finish(slot, FatalSnafu.fail());
                continue;
            }
            if self.jobs.blocked(slot, flushes) {
                return;
            }
            let job = &mut self.jobs.slots[usize::from(slot)];
            if job.changes() && self.image.holds() {
                // A zero leaves its blocks owned as zero before its record and its punch are done:
                // another queue's zero of them would find nothing left to do, and be answered
                // while the first one can still fail.
                let hold = if job.is_partial() || job.kind == Kind::Zero {
                    Hold::Alone
                } else {
                    Hold::Shared
                };
                if !self.generation.map.try_hold(job.blocks.clone(), hold) {
                    if !self.jobs.timer {
                        self.jobs.timer = true;
                        self.io.push_timer(TIMER, self.image.options.hold_retry);
                    }
                    return;
                }
                job.held = Some(hold);
            }
            self.jobs.waiting.pop_front();
            self.start(slot, flushes);
        }
    }

    fn start(&mut self, slot: u8, flushes: FlushPolicy) {
        let job = &mut self.jobs.slots[usize::from(slot)];
        self.jobs.started |= 1 << slot;
        if job.changes() {
            self.jobs.changing |= 1 << slot;
        }
        if job.is_partial() {
            job.edges = self.jobs.edges.pop();
        }
        job.phase = match job.kind {
            Kind::Flush if flushes == FlushPolicy::Sync => Phase::Sync,
            Kind::Flush => Phase::End,
            _ if job.len == 0 => Phase::End,
            Kind::Read => Phase::Read,
            Kind::Write => {
                let generation = &self.generation;
                if generation.writer.header.payload_cache == PayloadCache::Direct
                    && let Some(policy) = self.allocate.as_mut()
                {
                    job.ahead = policy.plan(job.offset, job.len, |blocks| {
                        generation.map.any_is(blocks, Ownership::Data)
                    });
                }
                Phase::Allocate
            }
            Kind::Zero if job.is_partial() => Phase::ReadEdge(0),
            Kind::Zero => Phase::Zero,
        };
        self.advance(slot);
    }

    /// Runs the job in `slot` on until it asks for an operation or ends.
    fn advance(&mut self, slot: u8) {
        let result = loop {
            let job = &mut self.jobs.slots[usize::from(slot)];
            match job.step(&self.generation, &self.image) {
                Ok(Step::On) => {}
                Ok(Step::Ask(asked)) => {
                    self.ask(slot, asked);
                    return;
                }
                Ok(Step::Done) => break Ok(()),
                Err(error) => break Err(error),
            }
        };
        self.finish(slot, result);
    }

    /// Gives the submitter the operation `asked` of the job in `slot`.
    #[allow(unsafe_code)]
    fn ask(&mut self, slot: u8, asked: Asked) {
        self.jobs.slots[usize::from(slot)].asked = Some(asked);
        self.jobs.asked += 1;
        let op = Op {
            user: u64::from(slot),
            io: self.generation.file(asked.target),
            offset: asked.offset,
            kind: asked.kind,
            again: asked.again,
        };
        // SAFETY: the segments are the job's, which keeps them where they are until the operation
        // completed; they name the guest's memory, which the caller of `enqueue_read` or
        // `enqueue_write` keeps valid until the request ended, the job's own edge buffers, or a
        // static record. The generation, which holds the file, is replaced only once the engine is
        // idle, and a drop of the engine waits for every operation.
        unsafe { self.io.push(op) };
    }

    /// The operation of the job in `slot` ended.
    fn completed(&mut self, slot: u8, result: io::Result<u64>) {
        let Some(asked) = self.jobs.slots[usize::from(slot)].asked.take() else {
            return;
        };
        let again = rustix::io::Errno::AGAIN.raw_os_error();
        if !asked.again
            && !asked.ignored
            && !self.jobs.broken
            && matches!(&result, Err(error) if error.raw_os_error() == Some(again))
        {
            // Some kernels answer so for direct I/O on a busy inode.
            self.ask(
                slot,
                Asked {
                    again: true,
                    ..asked
                },
            );
            return;
        }
        match asked.check(result) {
            Ok(()) if self.jobs.broken => self.finish(slot, FatalSnafu.fail()),
            Ok(()) => self.advance(slot),
            Err(error) => {
                if matches!(asked.kind, OpKind::Sync) {
                    // It may have lost what the guest saw complete.
                    self.image.fatal.store(true, Ordering::Release);
                }
                self.finish(slot, Err(error));
            }
        }
    }

    /// Ends the request in `slot`.
    fn finish(&mut self, slot: u8, result: Result<()>) {
        let bit = 1u128 << slot;
        let job = &mut self.jobs.slots[usize::from(slot)];
        if result.is_err() && self.jobs.changing & bit != 0 {
            // A change that failed may have allocated payload under blocks whose owner it left as
            // it was: every later zero punches, and an unseal clears them.
            self.image.stray.store(true, Ordering::Release);
        }
        if let Some(hold) = job.held.take() {
            self.generation.map.release(job.blocks.clone(), hold);
        }
        if let Some(edges) = job.edges.take()
            && self.jobs.edges.len() < KEPT_EDGES
        {
            self.jobs.edges.push(edges);
        }
        for list in [&mut job.segments, &mut job.run] {
            if list.capacity() > KEPT_SEGMENTS {
                *list = Vec::new();
            }
        }
        job.ahead = [None, None];
        self.jobs.started &= !bit;
        self.jobs.changing &= !bit;
        self.jobs.ended.push_back(Finished {
            id: job.id,
            result: result.map(|()| job.len),
        });
        self.jobs.free.push(slot);
    }

    /// Enters the kernel where there is a reason to. A kernel that takes nothing for now is asked
    /// again at the next completion, or as the caller's event loop comes round.
    fn enter(&mut self, wait: Wait) {
        if wait == Wait::No && self.io.untaken() == 0 {
            return;
        }
        let Err(error) = self.io.enter(wait) else {
            self.jobs.refused = None;
            return;
        };
        if self.jobs.broken {
            return;
        }
        let since = *self.jobs.refused.get_or_insert_with(Instant::now);
        if refused_for_now(&error) && since.elapsed() < REFUSED_FOR {
            let armed = self.jobs.asked + usize::from(self.jobs.timer);
            if armed <= self.io.untaken() {
                // The kernel holds nothing whose completion would wake the caller.
                self.io.signal();
            }
            return;
        }
        // Nothing starts any more; what the kernel holds ends by itself.
        self.jobs.broken = true;
        for user in self.io.abandon() {
            if user == TIMER {
                self.jobs.timer = false;
                continue;
            }
            self.jobs.asked = self.jobs.asked.saturating_sub(1);
            let slot = user as u8;
            let asked = self.jobs.slots[usize::from(slot)].asked.take();
            let op = asked.map_or("submit an operation", |asked| asked.what);
            let error = io::Error::from(error.kind());
            self.finish(slot, Err(IoSnafu { op }.into_error(error)));
        }
        self.pump();
        self.announce();
    }
}

#[cfg(test)]
#[path = "requests.test.rs"]
mod tests;
