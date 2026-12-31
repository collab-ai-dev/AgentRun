//! Flights: one fetch of a run of chunks, which every read of those chunks joins.
//!
//! A run's bytes are published in order and only grow: an attempt that delivers bytes the flight
//! already holds has them discarded before any checksum, decode or cache write, so racing and
//! hedged attempts keep each byte once by offset. A guest's read that joins waits only for the
//! bytes it lacks; background work waits for the whole run. Each waiter names the bytes it waits
//! for and is woken once, as they are there or the flight ended: a run of many frames that many
//! guests joined wakes each of them once, and not once for each frame.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use bytes::Bytes;
use parking_lot::Mutex;
use tokio::sync::Notify;

use crate::budget::RoomGuard;
use crate::metrics::{EngineMetrics, METRICS};
use crate::object::CHUNK;
use crate::recover::SourceId;

/// How a flight ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlightEnd {
    /// Every byte of the run arrived.
    Complete,
    /// Its fetch gave up: its deadline passed, its attempts were spent, or it was lost. A read that
    /// joined it has its own deadline and fetches what it still lacks.
    Failed(Arc<str>),
    /// Every source refused the object for good. A read with the same sources would hear the same,
    /// so every reader of the flight takes this end as its own.
    Refused(Arc<str>),
    /// The task of its fetch died. It says nothing of the object: whoever lacks its bytes looks
    /// again.
    Lost,
    /// A reader withdrew the run after a format check failed.
    Withdrawn,
}

/// Where a flight's cache write stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WriteState {
    /// Not begun: a withdrawal still stops it.
    NotBegun,
    /// Running: a withdrawal waits for it.
    Writing,
    /// Over, or never to happen.
    Done,
}

/// Who brought the bytes of a run: each source with where its bytes end, counted from the run's
/// start, neighbours of one source as one.
#[derive(Debug, Default)]
pub(crate) struct Brought(Vec<(u64, SourceId)>);

impl Brought {
    fn add(&mut self, end: u64, source: &SourceId) {
        match self.0.last_mut() {
            Some((last, by)) if by == source => *last = end,
            _ => self.0.push((end, source.clone())),
        }
    }

    /// The one source that brought every byte of `extent`.
    pub(crate) fn alone(&self, extent: Range<u64>) -> Option<&SourceId> {
        let (end, source) = self.0.iter().find(|(end, _)| extent.start < *end)?;
        (extent.end <= *end).then_some(source)
    }
}

/// A read that waits on a flight, from its join or claim until it is dropped.
#[derive(Debug)]
pub(crate) struct Reading {
    flight: Arc<Flight>,
    is_late: bool,
}

impl Reading {
    pub(crate) fn flight(&self) -> &Arc<Flight> {
        &self.flight
    }

    /// Whether the run was withdrawn before this read came to it: its bytes, though all of them are
    /// here, are none of this read's, which waits for the run's write and looks again. A read that
    /// waited already when the run was withdrawn takes what came: it began before.
    pub(crate) fn is_late(&self) -> bool {
        self.is_late
    }

    /// The read has its bytes of the run: what is left of the run goes on into the cache.
    pub(crate) fn served(&self) {
        self.flight.is_used.store(true, Ordering::Release);
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        if self.flight.readers.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.flight.left.notify_waiters();
            self.flight.left.notify_one();
        }
    }
}

/// A reader that waits for the run's first `until` bytes, or for its end.
#[derive(Debug)]
struct Waiter {
    until: u64,
    told: Arc<Notify>,
}

/// Takes its waiter back where the wait is dropped before it was told.
struct Leaves<'a> {
    flight: &'a Flight,
    told: Arc<Notify>,
}

impl Drop for Leaves<'_> {
    fn drop(&mut self) {
        let mut state = self.flight.state.lock();
        state
            .waiters
            .retain(|waiter| !Arc::ptr_eq(&waiter.told, &self.told));
    }
}

#[derive(Debug)]
struct State {
    segments: Vec<Bytes>,
    /// The segments before this one are not gathered any more.
    gathered: usize,
    waiters: Vec<Waiter>,
    buffers: Buffers,
    delivered: u64,
    /// Who brought the delivered bytes: each source with the end of what it brought, in order.
    brought: Brought,
    end: Option<FlightEnd>,
    write: WriteState,
    /// The run's cache write wrote every chunk of it.
    stored: bool,
    withdrawn: bool,
}

/// A frame below these bytes is small: it is a slice of a receive buffer that may be much larger,
/// and holds all of it until the run is written.
const SMALL_FRAME: usize = 4 << 10;
/// So many small frames in a row are copied into one buffer.
const SMALL_FRAMES: usize = 32;

impl State {
    /// Keeps `frame` as the run's next bytes. A sender of small frames costs a few copies of them,
    /// and neither an entry of the list for each nor the receive buffers they lie in.
    fn keep(&mut self, frame: Bytes) {
        let is_small = frame.len() < SMALL_FRAME;
        self.segments.push(frame);
        if !is_small {
            self.gathered = self.segments.len();
            return;
        }
        if self.segments.len() - self.gathered < SMALL_FRAMES {
            return;
        }
        let small = self.segments.split_off(self.gathered);
        let one = small.concat();
        let is_small = one.len() < SMALL_FRAME;
        self.segments.push(Bytes::from(one));
        if !is_small {
            self.gathered = self.segments.len();
        }
    }

    /// Takes the waiters whose bytes are there, every one of them once the fetch ended: they are
    /// told once the state's lock is let go.
    fn take_reached(&mut self) -> Vec<Arc<Notify>> {
        let (delivered, ended) = (self.delivered, self.end.is_some());
        let mut reached = Vec::new();
        self.waiters.retain(|waiter| {
            let there = ended || waiter.until <= delivered;
            if there {
                reached.push(Arc::clone(&waiter.told));
            }
            !there
        });
        reached
    }

    /// Ends the fetch; a fetch already ended keeps its end unless `replace`.
    fn set_end(&mut self, end: FlightEnd, replace: bool) {
        if replace || self.end.is_none() {
            self.end = Some(end);
        }
        self.buffers.end();
    }
}

/// The response buffers a flight keeps, counted in the families while it keeps them.
#[derive(Debug)]
struct Buffers {
    count: usize,
    bytes: u64,
    ended: bool,
    metrics: &'static EngineMetrics,
}

impl Buffers {
    fn keep(&mut self, bytes: u64) {
        self.count += 1;
        self.bytes += bytes;
        self.metrics.response_buffer_kept(bytes);
    }

    /// The fetch ended: its buffers outlive it from here.
    fn end(&mut self) {
        if !self.ended {
            self.ended = true;
            self.metrics.response_buffers_ended(self.bytes);
        }
    }
}

impl Drop for Buffers {
    fn drop(&mut self) {
        self.metrics
            .response_buffers_dropped(self.count, self.bytes, self.ended);
    }
}

/// One fetch of a run.
#[derive(Debug)]
pub struct Flight {
    id: u64,
    run: Range<u64>,
    start: u64,
    len: u64,
    state: Mutex<State>,
    /// Told of every change: the flight's own fetch waits on it.
    progress: Notify,
    write_done: Notify,
    promoted: Notify,
    demand: AtomicBool,
    /// How soon a start that joined it waits: 0 none did, 1 in the startup class's turns, 2 in
    /// its urgent lane.
    start_waits: AtomicU8,
    /// The reads that wait on it now.
    readers: AtomicUsize,
    /// A read ever waited on it.
    is_joined: AtomicBool,
    /// A read had bytes of it.
    is_used: AtomicBool,
    /// For a window asked ahead: the one after it is asked by whoever set this, or by its trigger.
    asked_next: AtomicBool,
    /// Told when the last read that waited on it left.
    left: Notify,
    /// When its fetch got its first place on the wire: its deadline counts from here.
    granted: OnceLock<tokio::time::Instant>,
    /// A window asked ahead of a stream, by the stream's window size in chunks.
    ahead: Option<u64>,
    /// The broker whose sources fetch it.
    owner: u64,
    /// The window budget this flight holds while on the wire.
    budget: Mutex<Option<RoomGuard>>,
}

impl Flight {
    /// A flight of chunks `run`, whose bytes are `[start, start + len)` of the object.
    pub(crate) fn new(
        id: u64,
        run: Range<u64>,
        start: u64,
        len: u64,
        demand: bool,
        ahead: Option<u64>,
    ) -> Self {
        Flight {
            id,
            run,
            start,
            len,
            state: Mutex::new(State {
                segments: Vec::new(),
                gathered: 0,
                waiters: Vec::new(),
                buffers: Buffers {
                    count: 0,
                    bytes: 0,
                    ended: false,
                    metrics: &METRICS,
                },
                delivered: 0,
                brought: Brought::default(),
                end: None,
                write: WriteState::NotBegun,
                stored: false,
                withdrawn: false,
            }),
            progress: Notify::new(),
            write_done: Notify::new(),
            promoted: Notify::new(),
            demand: AtomicBool::new(demand),
            start_waits: AtomicU8::new(0),
            readers: AtomicUsize::new(0),
            is_joined: AtomicBool::new(false),
            is_used: AtomicBool::new(false),
            asked_next: AtomicBool::new(false),
            left: Notify::new(),
            granted: OnceLock::new(),
            ahead,
            owner: 0,
            budget: Mutex::new(None),
        }
    }

    /// The same flight, fetched by the broker `owner`.
    pub(crate) fn owned_by(mut self, owner: u64) -> Self {
        self.owner = owner;
        self
    }

    /// The broker whose sources fetch it.
    pub(crate) fn owner(&self) -> u64 {
        self.owner
    }

    /// The same flight, its response buffers counted in `metrics` rather than the process's
    /// families.
    #[cfg(test)]
    pub(crate) fn counting_into(mut self, metrics: &'static EngineMetrics) -> Self {
        self.state.get_mut().buffers.metrics = metrics;
        self
    }

    /// Its fetch has a place on the wire; only the first one counts.
    pub(crate) fn grant(&self) {
        self.granted.get_or_init(tokio::time::Instant::now);
    }

    /// When its fetch got its first place on the wire.
    pub(crate) fn granted(&self) -> Option<tokio::time::Instant> {
        self.granted.get().copied()
    }

    /// The flight's ID, unique in its engine.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Its chunks.
    pub fn run(&self) -> Range<u64> {
        self.run.clone()
    }

    /// Its first byte in the object.
    pub fn start(&self) -> u64 {
        self.start
    }

    /// Its length in bytes.
    pub fn len(&self) -> u64 {
        self.len
    }

    /// Whether the run holds no byte (never: a run is at least one chunk).
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The bytes delivered so far, from its start.
    pub fn delivered(&self) -> u64 {
        self.state.lock().delivered
    }

    /// How it ended, if it did.
    pub fn end(&self) -> Option<FlightEnd> {
        self.state.lock().end.clone()
    }

    /// Whether a reader withdrew its run.
    pub(crate) fn is_withdrawn(&self) -> bool {
        self.state.lock().withdrawn
    }

    /// Whether a guest waits on it (it fetches as demand).
    pub fn is_demand(&self) -> bool {
        self.demand.load(Ordering::Acquire)
    }

    /// The window size of a window asked ahead, if this is one.
    pub(crate) fn ahead(&self) -> Option<u64> {
        self.ahead
    }

    /// A read comes to wait on it, as long as it keeps what this answers.
    pub(crate) fn read_by(self: &Arc<Self>) -> Reading {
        self.readers.fetch_add(1, Ordering::AcqRel);
        self.is_joined.store(true, Ordering::Release);
        Reading {
            flight: Arc::clone(self),
            is_late: self.is_withdrawn(),
        }
    }

    /// Whether what is on the wire is for nobody, `is_retired` where the broker that fetches it has
    /// no holder any more: no read waits on it, and the ones that did went without a byte (or its
    /// broker's guests are gone). One of which half is here is not: it warms the cache.
    pub(crate) fn is_for_nobody(&self, is_retired: bool) -> bool {
        let went = self.is_joined.load(Ordering::Acquire) && !self.is_used.load(Ordering::Acquire);
        if self.readers.load(Ordering::Acquire) > 0 || !(is_retired || went) {
            return false;
        }
        let state = self.state.lock();
        state.end.is_none() && state.delivered * 2 < self.len
    }

    /// Told when the last read that waited on it left.
    pub(crate) fn left(&self) -> &Notify {
        &self.left
    }

    /// A guest comes to wait on it: it is promoted to demand.
    pub(crate) fn join_guest(&self) {
        if !self.demand.swap(true, Ordering::AcqRel) {
            self.promoted.notify_waiters();
            self.promoted.notify_one();
        }
    }

    /// A guest reaches it, waiting on it or taking bytes that are here, or it ends and nobody did.
    /// Answers the size of the window where it is one asked ahead, to the first that calls this: the
    /// guest asks the next window, the end leaves a trigger for the guest that comes later.
    pub(crate) fn reach(&self) -> Option<u64> {
        let window = self.ahead?;
        (!self.asked_next.swap(true, Ordering::AcqRel)).then_some(window)
    }

    /// A start comes to wait on it, `urgent` where it can do nothing before: a flight of a fill
    /// leaves the fill's queue for the startup class's.
    pub(crate) fn join_start(&self, urgent: bool) {
        let soon = 1 + u8::from(urgent);
        if self.start_waits.fetch_max(soon, Ordering::AcqRel) < soon {
            self.promoted.notify_waiters();
            self.promoted.notify_one();
        }
    }

    /// Whether a start waits on it, and if so whether urgently.
    pub(crate) fn start_waits(&self) -> Option<bool> {
        match self.start_waits.load(Ordering::Acquire) {
            0 => None,
            soon => Some(soon > 1),
        }
    }

    /// Waits until the flight is promoted to demand.
    pub(crate) async fn promoted(&self) {
        self.raised(|| self.is_demand()).await;
    }

    /// Waits until who joined the flight makes `is_raised` true.
    pub(crate) async fn raised(&self, is_raised: impl Fn() -> bool) {
        loop {
            let notified = self.promoted.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if is_raised() {
                return;
            }
            notified.await;
        }
    }

    pub(crate) fn hold_budget(&self, guard: Option<RoomGuard>) {
        *self.budget.lock() = guard;
    }

    /// [`Flight::deliver_counted`] with no count.
    #[cfg(test)]
    pub(crate) fn deliver(&self, offset: u64, bytes: Bytes) -> u64 {
        let source = SourceId::Admitted(crate::source::SourceKind::ObjectStorage);
        self.deliver_counted(offset, bytes, &source, |_| {})
    }

    /// Takes `bytes` that start at object offset `offset`: the part that extends the delivered
    /// prefix is kept, the rest discarded. `counted` is told the bytes kept before any reader
    /// can take them, so a reader that has its bytes sees them counted. What is kept is noted as
    /// brought by `source`. Answers the bytes kept.
    pub(crate) fn deliver_counted(
        &self,
        offset: u64,
        bytes: Bytes,
        source: &SourceId,
        counted: impl FnOnce(u64),
    ) -> u64 {
        let mut state = self.state.lock();
        if state.end.is_some() {
            return 0;
        }
        let Some(relative) = offset.checked_sub(self.start) else {
            return 0;
        };
        if relative > state.delivered {
            // A gap: never kept (an attempt asks from at most the delivered prefix).
            return 0;
        }
        let skip = state.delivered - relative;
        let available = bytes.len() as u64;
        if skip >= available {
            return 0;
        }
        let take = (available - skip).min(self.len - state.delivered);
        let (from, to) = (skip as usize, (skip + take) as usize);
        counted(take);
        state.keep(bytes.slice(from..to));
        state.buffers.keep(take);
        state.delivered += take;
        let delivered = state.delivered;
        state.brought.add(delivered, source);
        let complete = state.delivered == self.len;
        if complete {
            state.set_end(FlightEnd::Complete, false);
        }
        let reached = state.take_reached();
        drop(state);
        if complete {
            *self.budget.lock() = None;
        }
        self.tell(reached);
        take
    }

    /// Ends the flight (a failure or a withdrawal); a flight already ended keeps its end.
    pub(crate) fn finish(&self, end: FlightEnd) {
        let reached = {
            let mut state = self.state.lock();
            state.set_end(end, false);
            state.take_reached()
        };
        *self.budget.lock() = None;
        self.tell(reached);
    }

    /// Wakes the fetch and the waiters `reached`, under no lock.
    fn tell(&self, reached: Vec<Arc<Notify>>) {
        self.progress.notify_waiters();
        for told in reached {
            told.notify_one();
        }
    }

    /// Copies the delivered bytes at object offset `offset` into `buf`; answers the bytes copied.
    pub fn copy_out(&self, offset: u64, buf: &mut [u8]) -> usize {
        let parts = self.parts(&self.state.lock(), offset, buf.len());
        gather(&parts, buf)
    }

    /// [`Flight::copy_out`] of a run not withdrawn: a withdrawn run copies nothing. The check and
    /// the hold on the bytes are one step, so no byte of a run withdrawn before it is copied.
    pub(crate) fn copy_kept(&self, offset: u64, buf: &mut [u8]) -> usize {
        let parts = {
            let state = self.state.lock();
            if state.withdrawn {
                return 0;
            }
            self.parts(&state, offset, buf.len())
        };
        gather(&parts, buf)
    }

    /// The delivered bytes from object offset `offset`, at most `len` of them, in order: held and
    /// not copied, so that no copy runs under the lock that the next delivery takes.
    fn parts(&self, state: &State, offset: u64, len: usize) -> Vec<Bytes> {
        let Some(relative) = offset.checked_sub(self.start) else {
            return Vec::new();
        };
        let want_end = (relative + len as u64).min(state.delivered);
        let mut parts = Vec::new();
        let mut segment_start = 0u64;
        for segment in &state.segments {
            if segment_start >= want_end {
                break;
            }
            let segment_end = segment_start + segment.len() as u64;
            if segment_end > relative {
                let from = relative.saturating_sub(segment_start) as usize;
                let to = (want_end.min(segment_end) - segment_start) as usize;
                parts.push(segment.slice(from..to));
            }
            segment_start = segment_end;
        }
        parts
    }

    /// Takes the note of who brought its bytes, once it leaves its object's table.
    pub(crate) fn take_brought(&self) -> Brought {
        std::mem::take(&mut self.state.lock().brought)
    }

    /// The run's bytes in order, once complete.
    pub(crate) fn segments(&self) -> Vec<Bytes> {
        self.state.lock().segments.clone()
    }

    /// Waits until the bytes up to object offset `until` arrived, or the flight ended without
    /// them. Answers `None` when they arrived, or the end that left them missing.
    pub async fn wait_for(&self, until: u64) -> Option<FlightEnd> {
        let target = until.saturating_sub(self.start).min(self.len);
        loop {
            self.reached(target).await;
            let state = self.state.lock();
            if state.delivered >= target {
                return None;
            }
            if let Some(end) = &state.end {
                return Some(end.clone());
            }
        }
    }

    /// Waits until the run's first `until` bytes are there or the flight ended. No other delivery
    /// wakes it.
    async fn reached(&self, until: u64) {
        let told = {
            let mut state = self.state.lock();
            if state.delivered >= until || state.end.is_some() {
                return;
            }
            let told = Arc::new(Notify::new());
            state.waiters.push(Waiter {
                until,
                told: Arc::clone(&told),
            });
            told
        };
        let leaves = Leaves { flight: self, told };
        leaves.told.notified().await;
    }

    /// Waits for any change: more bytes or an end.
    pub(crate) async fn changed_since(&self, delivered: u64) {
        loop {
            let notified = self.progress.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let state = self.state.lock();
                if state.delivered != delivered || state.end.is_some() {
                    return;
                }
            }
            notified.await;
        }
    }

    /// Waits for the flight's end.
    pub async fn wait_end(&self) -> FlightEnd {
        loop {
            if let Some(end) = self.end() {
                return end;
            }
            self.reached(u64::MAX).await;
        }
    }

    /// The offset an attempt asks from: the chunk where the delivered bytes stop.
    pub(crate) fn resume_offset(&self) -> u64 {
        let delivered = self.delivered();
        self.start + (delivered / CHUNK) * CHUNK
    }

    /// Begins the cache write, unless the run was withdrawn.
    pub(crate) fn begin_write(&self) -> bool {
        let mut state = self.state.lock();
        if state.withdrawn || state.write != WriteState::NotBegun {
            return false;
        }
        state.write = WriteState::Writing;
        true
    }

    /// Whether the cache write has begun and is not over.
    #[cfg(test)]
    pub(crate) fn is_being_written(&self) -> bool {
        self.state.lock().write == WriteState::Writing
    }

    /// Marks the cache write over (or never to happen); `stored` where it wrote the whole run.
    pub(crate) fn end_write(&self, stored: bool) {
        {
            let mut state = self.state.lock();
            state.write = WriteState::Done;
            state.stored = stored;
        }
        self.write_done.notify_waiters();
    }

    /// Whether the run's cache write wrote the whole run: `false` while it runs, and where it was
    /// skipped (no write-behind room, no cache), failed or withdrawn.
    pub(crate) fn stored(&self) -> bool {
        let state = self.state.lock();
        state.stored && !state.withdrawn
    }

    /// Withdraws the run: answers whether its write runs (and must be waited for).
    pub(crate) fn withdraw(&self) -> bool {
        let (writing, reached) = {
            let mut state = self.state.lock();
            state.withdrawn = true;
            state.set_end(FlightEnd::Withdrawn, true);
            (state.write == WriteState::Writing, state.take_reached())
        };
        *self.budget.lock() = None;
        self.tell(reached);
        self.write_done.notify_waiters();
        writing
    }

    /// Waits until the run's cache write is over, will never happen, or the run is withdrawn.
    pub async fn written(&self) {
        loop {
            let notified = self.write_done.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let state = self.state.lock();
                if state.write == WriteState::Done || state.withdrawn {
                    return;
                }
            }
            notified.await;
        }
    }

    /// Waits for a running cache write to end.
    pub(crate) async fn wait_write(&self) {
        loop {
            let notified = self.write_done.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.state.lock().write != WriteState::Writing {
                return;
            }
            notified.await;
        }
    }
}

/// Copies `parts` into `buf`, one after another; answers the bytes copied.
fn gather(parts: &[Bytes], buf: &mut [u8]) -> usize {
    let mut copied = 0;
    for part in parts {
        let to = copied + part.len();
        buf[copied..to].copy_from_slice(part);
        copied = to;
    }
    copied
}

#[cfg(test)]
#[path = "flight.test.rs"]
mod tests;
