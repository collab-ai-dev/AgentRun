//! The read again of bytes that their format's check refused.
//!
//! - A plain read would race the same sources once more, and the one that brought the damaged bytes,
//!   near and fast, would win once more. Here each source is asked alone, into a buffer that no
//!   other read sees, and only bytes that pass the check are answered and written to the cache.
//! - A flight remembers which source brought which of its bytes. The one that brought the whole
//!   refused span is asked last; where several did, none is held to have.
//! - One damaged frame of a template is met by every guest over it at the same moment: they share
//!   one such read, each until its own deadline.
//! - Once other bytes passed, each peer whose bytes were refused is passed over for the object, and
//!   one that did so with two objects for all of them.
//! - Nobody stands in for a broker's own source, a store: it is asked again for as long as its
//!   refused bytes differ from those before, which were then damaged on their way.
//! - A span that every source answers with refused bytes is no outage: the reader is told so, and
//!   fails with its format's own error.

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::{Arc, Weak};
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use ahash::AHashMap;
use bytes::{Bytes, BytesMut};
use parking_lot::Mutex;
use tokio::sync::OwnedMutexGuard;
use tokio::time::Instant;

use crate::broker::{BrokerInner, RangeBroker, SourceSlot};
use crate::error::{DeadlineExceededSnafu, Result, UnavailableSnafu};
use crate::fetch::{answered, kind_class};
use crate::metrics::{METRICS, Read};
use crate::object::{ObjectRef, ReadKind};
use crate::provider::ProviderRecord;
use crate::scheduler::RequestClass;
use crate::source::{FetchRequest, Priority, SourceFailure, SourceFault, SourceKind};

/// The sources that answered "not now" are asked again after this long, doubling up to
/// [`MOST_WAIT`].
const FIRST_WAIT: Duration = Duration::from_millis(10);
const MOST_WAIT: Duration = Duration::from_millis(250);

/// A run that left longer ago was read back from the disk: what is wrong with it now says nothing
/// of the source that brought it.
pub(crate) const BLAMED_FOR: Duration = Duration::from_secs(5);

/// Who brought bytes: a peer by its record, or one of a broker's admitted sources by its kind.
#[derive(Clone, Debug)]
pub(crate) enum SourceId {
    Admitted(SourceKind),
    Peer(Arc<ProviderRecord>),
}

impl PartialEq for SourceId {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (SourceId::Admitted(one), SourceId::Admitted(other)) => one == other,
            (SourceId::Peer(one), SourceId::Peer(other)) => one.key() == other.key(),
            _ => false,
        }
    }
}

impl SourceSlot {
    pub(crate) fn id(&self) -> SourceId {
        match &self.provider {
            Some(record) => SourceId::Peer(Arc::clone(record)),
            None => SourceId::Admitted(self.source.kind()),
        }
    }
}

/// How the one read again of a span ended, for those who waited for it.
#[derive(Clone, Debug)]
enum Answer {
    Checked(Bytes),
    /// No source had bytes that pass.
    Refused,
}

type Shared = tokio::sync::Mutex<Option<Answer>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Span {
    name: ObjectName,
    size: u64,
    offset: u64,
    length: u64,
}

/// The spans read again now, each once for the whole process.
#[derive(Debug, Default)]
pub(crate) struct Recoveries {
    running: Mutex<AHashMap<Span, Weak<Shared>>>,
}

impl Recoveries {
    /// The read again of `span`: the one that runs, or a new one. It goes with the last who holds
    /// it, so a later failure begins anew.
    fn join(&self, span: Span) -> Arc<Shared> {
        let mut running = self.running.lock();
        if let Some(there) = running.get(&span).and_then(Weak::upgrade) {
            return there;
        }
        running.retain(|_, one| one.strong_count() > 0);
        let new = Arc::new(Shared::default());
        running.insert(span, Arc::downgrade(&new));
        new
    }
}

/// What a reader whose check failed is given.
enum Joined {
    /// Another reader's read again answered meanwhile.
    Answered(Answer),
    /// It is the one that reads.
    Reads(OwnedMutexGuard<Option<Answer>>),
}

/// One read again.
struct Recovery {
    broker: Arc<BrokerInner>,
    object: ObjectRef,
    kind: ReadKind,
    /// The bytes asked, and those of the chunks that hold them, which are fetched.
    extent: Range<u64>,
    run: Range<u64>,
    after: Duration,
    deadline: Instant,
    answer: OwnedMutexGuard<Option<Answer>>,
    ask: VecDeque<SourceSlot>,
    /// Those asked again after the wait: they answered "not now", or other damaged bytes than before.
    later: VecDeque<SourceSlot>,
    wait: Duration,
    /// The source and the bytes that are checked now.
    checked: Option<(SourceSlot, Bytes)>,
    /// The sources whose bytes the check refused, one that brought the first ones among them.
    refused: Vec<SourceId>,
    /// The bytes of each admitted source that were refused last.
    damaged: Vec<(SourceId, Bytes)>,
    /// Bytes of this read were refused, and not only the first ones.
    is_refused: bool,
    said: String,
}

impl BrokerInner {
    fn time_for(&self, kind: ReadKind) -> Duration {
        if kind.is_guest() {
            self.settings.guest_deadline
        } else {
            self.settings.background_deadline
        }
    }

    /// Joins the read again of `extent`, waiting for the one that runs.
    async fn join_recovery(
        self: Arc<Self>,
        object: ObjectRef,
        extent: Range<u64>,
        kind: ReadKind,
    ) -> Result<Joined> {
        let after = self.time_for(kind);
        let span = Span {
            name: object.name,
            size: object.size,
            offset: extent.start,
            length: extent.end - extent.start,
        };
        let shared = self.engine.recoveries.join(span);
        let Ok(held) = tokio::time::timeout(after, shared.lock_owned()).await else {
            let object = object.name.to_string();
            return DeadlineExceededSnafu { object, after }.fail();
        };
        Ok(match &*held {
            Some(answer) => Joined::Answered(answer.clone()),
            None => Joined::Reads(held),
        })
    }

    /// Begins the read again of `extent`, which this node has let go of. `None` where the object has no
    /// remote source.
    fn begin_recovery(
        self: &Arc<Self>,
        object: ObjectRef,
        extent: Range<u64>,
        kind: ReadKind,
        answer: OwnedMutexGuard<Option<Answer>>,
        was_local: bool,
    ) -> Option<Recovery> {
        let after = self.time_for(kind);
        let now = Instant::now();
        let seed = extent.start ^ self.id;
        let mut ask = VecDeque::from(self.sources_for(&object, !kind.is_guest(), seed));
        if ask.is_empty() {
            return None;
        }
        self.stats.count(Read::FormatFailures, 1);
        let brought = (!was_local)
            .then(|| self.entry(&object).brought(&extent, now))
            .flatten();
        if let Some(blamed) = &brought
            && let Some(at) = ask.iter().position(|slot| slot.id() == *blamed)
            && let Some(slot) = ask.remove(at)
        {
            ask.push_back(slot);
        }
        let chunks = object.chunk_span(extent.start, extent.end - extent.start);
        let (start, length) = object.byte_span(&chunks);
        Some(Recovery {
            broker: Arc::clone(self),
            object,
            kind,
            run: start..start + length,
            extent,
            after,
            deadline: now + after,
            answer,
            ask,
            later: VecDeque::new(),
            wait: FIRST_WAIT,
            checked: None,
            refused: brought.into_iter().collect(),
            damaged: Vec::new(),
            is_refused: false,
            said: String::new(),
        })
    }
}

impl Recovery {
    /// The bytes of the extent from the next source that has them, to be checked; `None` where every
    /// source's bytes were refused.
    async fn next(&mut self) -> Result<Option<Bytes>> {
        loop {
            while let Some(slot) = self.ask.pop_front() {
                // An origin that is down is asked in its turn, and only once the others were.
                if let Some(outage) = slot.source.outage().filter(|outage| outage.is_down()) {
                    let is_first_round = self.wait == FIRST_WAIT;
                    if is_first_round && !(self.ask.is_empty() && self.later.is_empty()) {
                        self.later.push_back(slot);
                        continue;
                    }
                    if (tokio::time::timeout_at(self.deadline, outage.turn()).await).is_err() {
                        return self.past_deadline();
                    }
                }
                match self.fetch(&slot).await {
                    Ok(run) => {
                        let from = (self.extent.start - self.run.start) as usize;
                        let to = (self.extent.end - self.run.start) as usize;
                        let bytes = run.slice(from..to);
                        self.checked = Some((slot, run));
                        return Ok(Some(bytes));
                    }
                    Err(failure) => {
                        self.said = failure.to_string();
                        let is_out = matches!(
                            failure.fault,
                            SourceFault::NotHere | SourceFault::Lacks | SourceFault::Refused
                        );
                        if !is_out {
                            self.later.push_back(slot);
                        }
                    }
                }
                if Instant::now() >= self.deadline {
                    return self.past_deadline();
                }
            }
            if self.later.is_empty() {
                if self.is_refused {
                    return Ok(None);
                }
                return self.unavailable("no source had its bytes");
            }
            let again = Instant::now() + self.wait;
            if again >= self.deadline {
                return self.past_deadline();
            }
            tokio::time::sleep_until(again).await;
            self.wait = (self.wait * 2).min(MOST_WAIT);
            std::mem::swap(&mut self.ask, &mut self.later);
        }
    }

    fn unavailable<T>(&self, why: &str) -> Result<T> {
        self.broker.stats.count(Read::FormatUnrecovered, 1);
        UnavailableSnafu {
            object: self.object.name.to_string(),
            reason: format!("its bytes failed their check, and {why}: {}", self.said),
        }
        .fail()
    }

    fn past_deadline<T>(&self) -> Result<T> {
        self.broker.stats.count(Read::FormatUnrecovered, 1);
        DeadlineExceededSnafu {
            object: self.object.name.to_string(),
            after: self.after,
        }
        .fail()
    }

    /// The whole run from `slot`, under a place of its own.
    async fn fetch(&self, slot: &SourceSlot) -> Result<Bytes, SourceFailure> {
        let not_now = |why: &str| SourceFailure::new(SourceFault::NotNow, why);
        let broker = &self.broker;
        let (class, urgent) = kind_class(self.kind, broker.settings.background_class);
        let is_demand = class == RequestClass::Demand;
        let scheduler = &broker.engine.scheduler;
        let place = scheduler.acquire(class, broker.id, urgent, false);
        let _place = (tokio::time::timeout_at(self.deadline, place).await)
            .map_err(|_| not_now("no place in time"))?;
        let length = self.run.end - self.run.start;
        let asked = Instant::now();
        let deadline = self.deadline.min(asked + broker.settings.attempt_timeout);
        let read = match &slot.provider {
            Some(provider) => Some(provider.start(length, asked).ok_or_else(|| {
                SourceFailure::new(SourceFault::NotReady, "no read of the peer left")
            })?),
            None => None,
        };
        let request = FetchRequest {
            object: self.object,
            offset: self.run.start,
            length,
            deadline,
            priority: if is_demand {
                Priority::Foreground
            } else {
                Priority::Background
            },
        };
        broker.stats.count(Read::SourceAttempts, 1);
        let mut granted = None;
        let fetched = tokio::time::timeout_at(deadline, async {
            let mut body = slot.source.fetch(request).await?;
            granted = body.granted();
            let mut run = BytesMut::with_capacity(length as usize);
            while (run.len() as u64) < length {
                let Some(frame) = body.next().await? else {
                    return Err(not_now("an early end of body"));
                };
                let left = length as usize - run.len();
                run.extend_from_slice(frame.get(..left).unwrap_or(&frame));
            }
            broker.stats.count(Read::FetchedBytes, length);
            if slot.provider.is_some() {
                METRICS.peer_fetched(length);
            }
            Ok(run.freeze())
        })
        .await
        .unwrap_or_else(|_| Err(not_now("the attempt timed out")));
        if let (Some(provider), Some(read)) = (&slot.provider, read) {
            let ended = answered(&fetched, granted, self.object.name, is_demand);
            provider.finish(read, ended, Instant::now());
        }
        fetched
    }

    /// The bytes last answered failed the check.
    fn refuse(&mut self) {
        self.is_refused = true;
        let Some((slot, run)) = self.checked.take() else {
            return;
        };
        tracing::warn!(object = %self.object.name, at = self.run.start, source = ?slot.source.kind(), "a source's bytes failed their format's check");
        let id = slot.id();
        if !self.refused.contains(&id) {
            self.refused.push(id.clone());
        }
        if slot.provider.is_some() {
            return;
        }
        match self.damaged.iter_mut().find(|(one, _)| *one == id) {
            // The same bytes twice: what it has is damaged.
            Some((_, last)) if *last == run => return,
            Some((_, last)) => *last = run,
            None => self.damaged.push((id, run)),
        }
        self.later.push_back(slot);
    }

    /// The bytes last answered passed: whoever waits has them, the sources whose bytes were refused
    /// are told, and the run is written behind the answer.
    fn pass(mut self, extent: Bytes) {
        let Some((slot, run)) = self.checked.take() else {
            return;
        };
        let (good, now) = (slot.id(), Instant::now());
        for refused in self.refused.iter().filter(|one| **one != good) {
            if let SourceId::Peer(record) = refused {
                record.damaged(self.object.name, now);
            }
        }
        *self.answer = Some(Answer::Checked(extent));
        let broker = Arc::clone(&self.broker);
        let Some(cache) = broker.cache.clone() else {
            return;
        };
        let Some(room) = broker.engine.guest_room.try_take(run.len() as u64) else {
            broker.stats.count(Read::CacheWritesSkipped, 1);
            return;
        };
        let object = broker.marked(&self.object);
        let first = object.chunk_span(self.run.start, 1).start;
        let runtime = broker.runtime.clone();
        runtime.spawn(async move {
            let write = move || cache.write_run(&object, first, &[run]);
            let lane = &broker.engine.guest_writes;
            if !matches!(lane.run(&broker.runtime, write).await, Some(Ok(()))) {
                broker.stats.count(Read::CacheWriteFailures, 1);
            }
            drop(room);
        });
    }

    /// Every source's bytes were refused.
    fn give_up(mut self) {
        self.broker.stats.count(Read::FormatUnrecovered, 1);
        tracing::warn!(object = %self.object.name, at = self.run.start, "every source's bytes failed their format's check");
        *self.answer = Some(Answer::Refused);
    }
}

/// Copies `bytes` of a finished read again into `buf`; answers whether `check` takes them.
fn take(answer: &Answer, buf: &mut [u8], check: &mut dyn FnMut(&[u8]) -> bool) -> bool {
    match answer {
        Answer::Checked(bytes) if bytes.len() == buf.len() => {
            buf.copy_from_slice(bytes);
            check(buf)
        }
        Answer::Checked(_) | Answer::Refused => false,
    }
}

impl RangeBroker {
    /// Reads `buf` at `offset` of `object` again, whose bytes failed the format's `check`: the node
    /// lets go of what it keeps of them ([`RangeBroker::withdraw`]), and each source is asked
    /// alone until bytes pass. Answers whether any did; where none did the bytes of `buf` are
    /// unspecified. Readers of one span share one such read. An object with no remote source is read
    /// once more from what else the node holds.
    pub async fn read_again(
        &self,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        kind: ReadKind,
        check: &(dyn Fn(&[u8]) -> bool + Send + Sync),
    ) -> Result<bool> {
        let extent = object.extent_of(offset, buf.len() as u64)?;
        let inner = &self.inner;
        let mut check = |bytes: &[u8]| check(bytes);
        if extent.is_empty() {
            return Ok(check(buf));
        }
        let joined = Arc::clone(inner).join_recovery(*object, extent.clone(), kind);
        let answer = match joined.await? {
            Joined::Answered(answer) => return Ok(take(&answer, buf, &mut check)),
            Joined::Reads(answer) => answer,
        };
        let by = Instant::now() + inner.settings.waits(kind);
        let was_local = (self.let_go(object, offset, buf.len() as u64, by)).await?;
        let Some(mut recovery) = inner.begin_recovery(*object, extent, kind, answer, was_local)
        else {
            self.read(object, offset, buf, kind).await?;
            return Ok(check(buf));
        };
        while let Some(bytes) = recovery.next().await? {
            if check(&bytes) {
                buf.copy_from_slice(&bytes);
                recovery.pass(bytes);
                return Ok(true);
            }
            recovery.refuse();
        }
        recovery.give_up();
        Ok(false)
    }

    /// [`RangeBroker::read_again`] from a thread that may block, which runs `check`; the rules of
    /// [`RangeBroker::read_blocking`].
    pub fn read_again_blocking(
        &self,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        kind: ReadKind,
        check: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<bool> {
        let extent = object.extent_of(offset, buf.len() as u64)?;
        if extent.is_empty() {
            return Ok(check(buf));
        }
        let inner = &self.inner;
        let joined = Arc::clone(inner).join_recovery(*object, extent.clone(), kind);
        let answer = match self.wait_on(joined)?? {
            Joined::Answered(answer) => return Ok(take(&answer, buf, check)),
            Joined::Reads(answer) => answer,
        };
        let by = Instant::now() + inner.settings.waits(kind);
        let was_local = self.let_go_blocking(object, offset, buf.len() as u64, by)?;
        let Some(mut recovery) = inner.begin_recovery(*object, extent, kind, answer, was_local)
        else {
            self.read_blocking(object, offset, buf, kind)?;
            return Ok(check(buf));
        };
        loop {
            let (back, bytes) = self.wait_on(async move {
                let bytes = recovery.next().await;
                (recovery, bytes)
            })?;
            recovery = back;
            let Some(bytes) = bytes? else {
                recovery.give_up();
                return Ok(false);
            };
            if check(&bytes) {
                buf.copy_from_slice(&bytes);
                recovery.pass(bytes);
                return Ok(true);
            }
            recovery.refuse();
        }
    }
}
