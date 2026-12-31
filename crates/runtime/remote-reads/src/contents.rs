//! What every reader of one object shares: its flights, sequential streams and readahead
//! triggers, and whether its format checks its bytes itself.
//!
//! - **One entry for each content.** The brokers of an engine that read the same object (its name
//!   and size) share one [`ObjectEntry`]: a chunk that one backing fetches, every other backing
//!   waits for. The bytes are the same for every reader, and a broker names only objects that its
//!   own grant admits.
//! - **What stays with a broker**: its sources and their credentials, its counts, its place in the
//!   scheduler and whether its misses widen.
//! - **Lifetime.** The map holds its entries weakly: an entry goes with its last broker and its
//!   last flight.
//! - **Locks.** An entry's flights are locked before its streams, never after.

use std::collections::{BTreeMap, VecDeque};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use agentrun_artifact_format::ObjectName;
use ahash::AHashMap;
use parking_lot::{Mutex, MutexGuard};
use tokio::time::Instant;

use crate::flight::{Brought, Flight};
use crate::object::ObjectRef;
use crate::recover::{BLAMED_FOR, SourceId};
use crate::stream::{Streams, WindowRules};

/// The runs of released flights an entry remembers: a read that looked in the cache before more
/// of them left looks again.
const RELEASED_KEPT: usize = 64;

/// The readers an entry keeps the streams of at most.
const STREAMED_READERS: usize = 16;

/// Entries below which the map is not swept.
const SWEPT_FROM: usize = 256;

/// The entries of every object that a broker of the engine reads.
#[derive(Debug, Default)]
pub(crate) struct Contents {
    map: Mutex<Map>,
}

#[derive(Debug, Default)]
struct Map {
    entries: AHashMap<(ObjectName, u64), Weak<ObjectEntry>>,
    /// The entries at which the dead ones are swept next.
    sweep_at: usize,
}

impl Contents {
    /// The entry of `object`, with one reader more; [`ObjectEntry::leave`] takes the reader back.
    pub(crate) fn join(&self, object: &ObjectRef) -> Arc<ObjectEntry> {
        let key = (object.name, object.size);
        let mut map = self.map.lock();
        let held = map.entries.get(&key).and_then(Weak::upgrade);
        let entry = held.unwrap_or_else(|| {
            if map.entries.len() >= map.sweep_at.max(SWEPT_FROM) {
                map.entries.retain(|_, entry| entry.strong_count() > 0);
                map.sweep_at = map.entries.len() * 2;
            }
            let entry = Arc::new(ObjectEntry::default());
            map.entries.insert(key, Arc::downgrade(&entry));
            entry
        });
        entry.readers.fetch_add(1, Ordering::Relaxed);
        entry
    }
}

/// A window to ask once a guest reads in the one before it, which closed with no guest joined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Trigger {
    /// The first chunk of the window that closed.
    pub at: u64,
    /// The chunk after it, where the next one starts.
    pub from: u64,
    /// Its length.
    pub window: u64,
}

/// One object's flights, streams and readahead triggers.
#[derive(Debug, Default)]
pub(crate) struct ObjectEntry {
    flights: Mutex<Flights>,
    /// The flights that left the table, counted under its lock.
    released: AtomicU64,
    /// The brokers that read the object.
    readers: AtomicUsize,
    pub(crate) streams: Mutex<Streams>,
    armed: AtomicBool,
    triggers: Mutex<Vec<Trigger>>,
    /// Whether an opener of the process found that the object's format checks every byte of it.
    /// Never taken back.
    format_checked: AtomicBool,
}

/// The table of an object's flights: disjoint runs, by their first chunk.
#[derive(Debug, Default)]
pub(crate) struct Flights {
    table: BTreeMap<u64, Arc<Flight>>,
    /// The last flights that left the table, the newest last.
    left: VecDeque<Left>,
    /// The flights that ever left it.
    count: u64,
}

/// A flight that left the table.
#[derive(Debug)]
struct Left {
    /// Its chunks, and its bytes of the object.
    run: Range<u64>,
    bytes: Range<u64>,
    brought: Brought,
    at: Instant,
}

impl Flights {
    /// The flight that fetches `chunk`.
    pub(crate) fn covering(&self, chunk: u64) -> Option<&Arc<Flight>> {
        (self.table.range(..=chunk).next_back())
            .map(|(_, flight)| flight)
            .filter(|flight| flight.run().contains(&chunk))
    }

    /// The flights whose runs meet chunks `span`, the last first.
    pub(crate) fn meeting(&self, span: &Range<u64>) -> Vec<Arc<Flight>> {
        // Disjoint: walked back from the span's end.
        (self.table.range(..span.end).rev())
            .map(|(_, flight)| flight)
            .take_while(|flight| flight.run().end > span.start)
            .cloned()
            .collect()
    }

    /// Puts `flight` into the table, where no flight meets its run.
    pub(crate) fn insert(&mut self, flight: &Arc<Flight>) {
        self.table.insert(flight.run().start, Arc::clone(flight));
    }

    /// Whether a flight that met chunks `span` left the table after `seen` flights had: what a
    /// look in the cache before that found missing may be there now. Also where too many left to
    /// tell.
    pub(crate) fn left_since(&self, seen: u64, span: &Range<u64>) -> bool {
        let since = usize::try_from(self.count.saturating_sub(seen)).unwrap_or(usize::MAX);
        since > self.left.len()
            || (self.left.iter().rev().take(since))
                .any(|Left { run, .. }| run.start < span.end && span.start < run.end)
    }
}

impl ObjectEntry {
    /// Marks the object as one whose format checks every byte itself: what the process fetches
    /// of it from now on is recorded without a checksum of its own.
    pub(crate) fn mark_format_checked(&self) {
        self.format_checked.store(true, Ordering::Relaxed);
    }

    /// Whether it is marked so.
    pub(crate) fn is_format_checked(&self) -> bool {
        self.format_checked.load(Ordering::Relaxed)
    }

    /// The table of flights, locked.
    pub(crate) fn lock(&self) -> MutexGuard<'_, Flights> {
        self.flights.lock()
    }

    /// The flights that left the table until now: taken before a look in the cache, and told to
    /// [`Flights::left_since`] after it.
    pub(crate) fn released(&self) -> u64 {
        self.released.load(Ordering::Acquire)
    }

    /// Takes `flight` out of the table, if it is still there; answers whether it was.
    pub(crate) fn release(&self, flight: &Arc<Flight>) -> bool {
        let mut flights = self.flights.lock();
        let start = flight.run().start;
        let there = (flights.table.get(&start)).is_some_and(|held| Arc::ptr_eq(held, flight));
        if there {
            flights.table.remove(&start);
            self.left(&mut flights, flight);
        }
        there
    }

    /// Puts `next`, a window of `window` chunks that begins where `flight` does and ends earlier, in
    /// `flight`'s place; the stream that went on after `flight` goes on after `next`. Answers
    /// whether it did: not where `flight` left the table before.
    pub(crate) fn narrow(&self, flight: &Arc<Flight>, next: &Arc<Flight>, window: u64) -> bool {
        let mut flights = self.flights.lock();
        let start = flight.run().start;
        let there = (flights.table.get(&start)).is_some_and(|held| Arc::ptr_eq(held, flight));
        if there {
            self.left(&mut flights, flight);
            // Locked after the flights, as a claim does.
            (self.streams.lock()).shorten(flight.run().end, next.run().end, window);
            flights.insert(next);
        }
        there
    }

    /// Withdraws every flight whose run meets chunks `span`: its bytes answer nobody any more, and
    /// it leaves the table, its run never written. One whose write already runs stays until the
    /// write is over, so that nobody fetches and writes the same chunks beside it; those are
    /// answered.
    pub(crate) fn withdraw(&self, span: &Range<u64>) -> Vec<Arc<Flight>> {
        let mut flights = self.flights.lock();
        let mut writing = Vec::new();
        for flight in flights.meeting(span) {
            if flight.withdraw() {
                writing.push(flight);
                continue;
            }
            flights.table.remove(&flight.run().start);
            self.left(&mut flights, &flight);
        }
        writing
    }

    /// The one source that brought all the bytes `extent` of the object in the last flight that
    /// fetched them, where that one left the table lately.
    pub(crate) fn brought(&self, extent: &Range<u64>, now: Instant) -> Option<SourceId> {
        let flights = self.flights.lock();
        let left = (flights.left.iter().rev())
            .find(|left| left.bytes.start <= extent.start && extent.end <= left.bytes.end)?;
        if now.saturating_duration_since(left.at) > BLAMED_FOR {
            return None;
        }
        let from = left.bytes.start;
        let source = (left.brought).alone(extent.start - from..extent.end - from);
        source.cloned()
    }

    fn left(&self, flights: &mut Flights, flight: &Flight) {
        if flights.left.len() == RELEASED_KEPT {
            flights.left.pop_front();
        }
        flights.left.push_back(Left {
            run: flight.run(),
            bytes: flight.start()..flight.start() + flight.len(),
            brought: flight.take_brought(),
            at: Instant::now(),
        });
        flights.count += 1;
        self.released.store(flights.count, Ordering::Release);
    }

    /// The flights in the table now, the first first.
    pub(crate) fn flights(&self) -> Vec<Arc<Flight>> {
        self.flights.lock().table.values().cloned().collect()
    }

    /// A broker that reads the object lets its entry go.
    pub(crate) fn leave(&self) {
        self.readers.fetch_sub(1, Ordering::Relaxed);
    }

    /// `rules` for the entry's streams: each reader keeps as many as they say.
    pub(crate) fn rules(&self, rules: WindowRules) -> WindowRules {
        let readers = self.readers.load(Ordering::Relaxed);
        WindowRules {
            streams: rules.streams.max(1) * readers.clamp(1, STREAMED_READERS),
            ..rules
        }
    }

    /// Keeps `trigger`, and at most `most` of them: the oldest goes.
    pub(crate) fn arm(&self, trigger: Trigger, most: usize) {
        let mut triggers = self.triggers.lock();
        if triggers.len() >= most.max(1) {
            triggers.remove(0);
        }
        triggers.push(trigger);
        self.armed.store(true, Ordering::Relaxed);
    }

    /// Takes the trigger whose window a read of chunks `span` meets. One atomic load where none is
    /// armed.
    pub(crate) fn fire(&self, span: &Range<u64>) -> Option<Trigger> {
        if !self.armed.load(Ordering::Relaxed) {
            return None;
        }
        let mut triggers = self.triggers.lock();
        let at = (triggers.iter()).position(|t| t.at < span.end && span.start < t.from)?;
        let fired = triggers.remove(at);
        self.armed.store(!triggers.is_empty(), Ordering::Relaxed);
        Some(fired)
    }
}

#[cfg(test)]
#[path = "contents.test.rs"]
mod tests;
