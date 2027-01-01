//! The slot stock: ready slots kept for creates, and what a refill worker does next: recycle,
//! attach, build or destroy.
//!
//! Everything here decides and nothing waits: no clock, no lock, no kernel. The refill workers
//! carry each decision out and report back; a decision and the count it changes are one step.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use snafu::ensure;

use crate::error::{InvalidSettingSnafu, Result};
use crate::metrics::{Doom, NET_METRICS};
use crate::names::IfName;
use crate::pace::{Backoff, BuildTicket, Pace, Told};

/// The longest the stock makes way for starts that follow each other: a busy node has one
/// nearly always, and what waits for a quiet moment would wait without end.
pub const YIELD_MOST: Duration = Duration::from_secs(5);

/// How long a stock from which nothing is taken and to which nothing comes back keeps a raised
/// target, and the ready slots past its low watermark.
pub const TARGET_RELAX: Duration = Duration::from_secs(300);

/// How long a released slot may wait for its retirement and its VMM's exit.
pub const RELEASE_READY: Duration = Duration::from_secs(5);

/// The time between two destructions, whatever waits.
pub const DESTROY_PACE: Duration = Duration::from_millis(100);

/// Past this many waiting, destruction goes on beside starts, at its pace.
pub const DESTROY_URGENT: usize = 256;

/// How soon the pools are asked again after they had nothing to give, where no sweep says so
/// before.
pub const SPENT_RECHECK: Duration = Duration::from_secs(1);

/// How soon a slot whose queue another process holds is attached again.
pub const ATTACH_AGAIN: Duration = Duration::from_millis(100);

/// How often a slot is attached before it is destroyed.
pub const ATTACH_TRIES: u32 = 3;

/// How soon a link that did not go is removed again, by the tries before; the last stands for
/// every later one.
const REMOVE_AGAIN: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(10),
    Duration::from_secs(60),
];

/// The most refill workers, and the most creates that build their own slots at once.
const MOST_AT_ONCE: usize = 64;

/// The settings of the stock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StockSettings {
    /// Slots the refill builds up to; a create that finds none ready raises that target.
    pub low_watermark: usize,
    /// Slots the stock keeps, and the most its target grows to; 0 keeps none.
    pub high_watermark: usize,
    /// Refill workers: recycle, attach, build and destroy; 1 to 64.
    pub refill_workers: usize,
    /// Creates that may build their own slot at once; 1 to 64.
    pub inline_builds: usize,
}

impl Default for StockSettings {
    fn default() -> Self {
        StockSettings {
            low_watermark: 1_024,
            high_watermark: 2_048,
            refill_workers: 8,
            inline_builds: 8,
        }
    }
}

impl StockSettings {
    /// Checks the settings.
    pub fn check(&self) -> Result<()> {
        ensure!(
            self.low_watermark <= self.high_watermark,
            InvalidSettingSnafu {
                reason: "the slot stock's low watermark is above its high watermark"
            }
        );
        ensure!(
            (1..=MOST_AT_ONCE).contains(&self.refill_workers),
            InvalidSettingSnafu {
                reason: "the slot stock's refill workers are 1 to 64"
            }
        );
        ensure!(
            (1..=MOST_AT_ONCE).contains(&self.inline_builds),
            InvalidSettingSnafu {
                reason: "the creates that build their own slot at once are 1 to 64"
            }
        );
        Ok(())
    }

    /// The urgent floor: a sixteenth of the low watermark, 1 to 64. Below it a refill keeps to no
    /// single build beside a start, and while starts run no pooled process takes a slot.
    pub fn urgent_floor(&self) -> usize {
        (self.low_watermark / 16).clamp(1, 64)
    }

    /// The most released slots that wait to be ready.
    fn released_most(&self) -> usize {
        self.high_watermark.max(64)
    }
}

/// A TAP in the hub that belongs to no slot: only its removal is left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stray {
    /// Its name.
    pub tap: IfName,
    tries: u32,
}

/// What a refill worker does next.
#[derive(Debug, PartialEq, Eq)]
pub enum Work<T> {
    /// Recycle this released slot into the stock, then report [`SlotStock::recycled`],
    /// [`SlotStock::recycle_waits`] or [`SlotStock::recycle_failed`].
    Recycle(T),
    /// Attach this slot of an earlier process, then report [`SlotStock::attached`] or
    /// [`SlotStock::attach_failed`].
    Attach(Attaching<T>, BuildTicket),
    /// Build one slot, then report [`SlotStock::built`], [`SlotStock::build_waits`] or
    /// [`SlotStock::build_failed`].
    Build(BuildTicket),
    /// Destroy this slot, then report [`SlotStock::destroyed`]: its generation retires.
    Destroy(T),
    /// Remove this link, then report [`SlotStock::destroyed`], and [`SlotStock::stray_stays`]
    /// where it did not go.
    Remove(Stray),
    /// Nothing now, and nothing before this long by time alone; none where only an event brings
    /// work.
    Idle(Option<Duration>),
}

#[derive(Debug)]
struct Released<T> {
    slot: T,
    at: Instant,
    retired: bool,
    exited: bool,
}

/// A slot of an earlier process whose queue is still to be attached.
#[derive(Debug, PartialEq, Eq)]
pub struct Attaching<T> {
    /// The slot.
    pub slot: T,
    tries: u32,
    not_before: Option<Instant>,
}

/// A released slot's ticket: the key its retirement and its VMM's exit are reported under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReleaseTicket(u64);

/// The slot stock of a node.
#[derive(Debug)]
pub struct SlotStock<T> {
    settings: StockSettings,
    /// Slots the refill builds up to; the stock keeps more that come back.
    target: usize,
    ready: VecDeque<T>,
    /// Slots of the process before this one, their queues not attached yet: on their way.
    attaching: VecDeque<Attaching<T>>,
    /// The builds and attaches that run.
    pace: Pace,
    /// Those of them that will be stocked: every one of them, less the ones reported.
    building: usize,
    recycling: usize,
    inline_running: usize,
    backoff: Backoff,
    /// The pools had nothing to give: no build and no recycle until a sweep, or this time.
    spent_until: Option<Instant>,
    /// Since when starts follow each other with no quiet time between them.
    busy_since: Option<Instant>,
    /// The last take, recycle or return, or the first step of a worker, which begins the first
    /// quiet spell.
    moved: Option<Instant>,
    /// Released slots that wait for their retirement or their VMM's exit, oldest first.
    released: BTreeMap<ReleaseTicket, Released<T>>,
    /// Released slots whose both came, in that order.
    clean: VecDeque<T>,
    next_ticket: u64,
    /// The tickets of slots that waited in vain, for who keeps what they waited for.
    given_up: Vec<ReleaseTicket>,
    doomed: VecDeque<T>,
    /// Links that belong to no slot, by when they are to be removed and in the order they came.
    strays: BTreeMap<(Instant, u64), Stray>,
    next_stray: u64,
    destroying: bool,
    last_destroy: Option<Instant>,
}

impl<T> SlotStock<T> {
    /// An empty stock.
    pub fn new(settings: StockSettings) -> Result<Self> {
        settings.check()?;
        Ok(SlotStock {
            settings,
            target: settings.low_watermark,
            ready: VecDeque::new(),
            attaching: VecDeque::new(),
            pace: Pace::default(),
            building: 0,
            recycling: 0,
            inline_running: 0,
            backoff: Backoff::default(),
            spent_until: None,
            busy_since: None,
            moved: None,
            released: BTreeMap::new(),
            clean: VecDeque::new(),
            next_ticket: 0,
            given_up: Vec::new(),
            doomed: VecDeque::new(),
            strays: BTreeMap::new(),
            next_stray: 0,
            destroying: false,
            last_destroy: None,
        })
    }

    /// The target.
    pub fn target(&self) -> usize {
        self.target
    }

    /// Ready slots.
    pub fn ready(&self) -> usize {
        self.ready.len()
    }

    /// Slots of an earlier process whose queues are still to be attached.
    pub fn attaching(&self) -> usize {
        self.attaching.len()
    }

    /// Builds and attaches that run.
    pub fn building(&self) -> usize {
        self.building
    }

    /// Recycles that run.
    pub fn recycling(&self) -> usize {
        self.recycling
    }

    /// The builds that may run at once, where no start does.
    pub fn allowance(&self) -> usize {
        self.pace.allowed()
    }

    /// Creates that build their own slot now.
    pub fn inline_running(&self) -> usize {
        self.inline_running
    }

    /// Released slots not in the stock again yet.
    pub fn released(&self) -> usize {
        self.released.len() + self.clean.len()
    }

    /// Slots waiting to be destroyed.
    pub fn doomed(&self) -> usize {
        self.doomed.len()
    }

    /// Links of no slot waiting to be removed.
    pub fn strays(&self) -> usize {
        self.strays.len()
    }

    /// Every slot the stock keeps in one of its places; those a worker works on are with it.
    pub fn slots(&self) -> usize {
        self.ready.len() + self.attaching.len() + self.released() + self.doomed.len()
    }

    /// The ready slots, and those on their way.
    fn supply(&self) -> usize {
        self.ready.len() + self.attaching.len() + self.building + self.recycling
    }

    /// Whether the refill has a slot to make.
    pub fn is_short(&self) -> bool {
        self.supply() < self.target
    }

    /// Whether a create may build its own slot now.
    pub fn may_build_inline(&self) -> bool {
        self.inline_running < self.settings.inline_builds
    }

    /// Whether the stock makes way for starts at `now`: for [`YIELD_MOST`] at most while they
    /// follow each other, then not again before a quiet time.
    fn makes_way(&mut self, now: Instant, busy: bool) -> bool {
        if !busy {
            self.busy_since = None;
            return false;
        }
        let since = *self.busy_since.get_or_insert(now);
        now.saturating_duration_since(since) < YIELD_MOST
    }

    /// A create takes a ready slot, oldest first. One that finds none reports
    /// [`SlotStock::missed`] once.
    pub fn take(&mut self, now: Instant) -> Option<T> {
        self.moved = Some(now);
        self.ready.pop_front()
    }

    /// A create found no slot: the target grows by one, up to the high watermark. The create
    /// waits for a refill, or builds its own under a permit.
    pub fn missed(&mut self, now: Instant) {
        self.moved = Some(now);
        self.target = (self.target + 1).min(self.settings.high_watermark);
    }

    /// The process pool takes a ready slot, oldest first, for a pooled VMM process born holding
    /// its TAP queue. It moves no target: the refill builds the target again, the pooled jails
    /// sitting beside the stock. None while creates wait, nor the last ones above the urgent
    /// floor while starts run: a start needs them first.
    pub fn take_for_pool(&mut self, now: Instant, waiting: usize, busy: bool) -> Option<T> {
        let kept = if busy {
            self.settings.urgent_floor()
        } else {
            0
        };
        if waiting > 0 || self.ready.len() <= kept {
            return None;
        }
        self.moved = Some(now);
        self.ready.pop_front()
    }

    /// A start took a pooled process with the slot it held: demand as any take's, though the
    /// stock gave the slot out before.
    pub fn taken_with_process(&mut self, now: Instant) {
        self.moved = Some(now);
    }

    /// A slot no guest used comes back: ready again as it was, up to the high watermark; past it
    /// the slot is queued for destruction. Answers whether it was kept.
    pub fn returned_unused(&mut self, slot: T, now: Instant) -> bool {
        self.moved = Some(now);
        self.stock(slot)
    }

    /// Puts back the slot of a pooled process at the stop, past the high watermark too: it is
    /// recorded for the next process, which decides.
    pub fn returned_at_stop(&mut self, slot: T) {
        self.ready.push_back(slot);
    }

    /// Adds the slot of an earlier process, whose queue a worker attaches, up to the high
    /// watermark; past it the slot is queued for destruction. Answers whether it was kept.
    pub fn adopt(&mut self, slot: T) -> bool {
        if self.supply() >= self.settings.high_watermark {
            self.doom(slot, Doom::NoRoom);
            return false;
        }
        self.attaching.push_back(Attaching {
            slot,
            tries: 0,
            not_before: None,
        });
        true
    }

    fn stock(&mut self, slot: T) -> bool {
        if self.supply() >= self.settings.high_watermark {
            self.doom(slot, Doom::NoRoom);
            return false;
        }
        self.ready.push_back(slot);
        true
    }

    /// Takes a permit for a create to build its own slot; `false` while all are in use.
    pub fn inline_permit(&mut self) -> bool {
        let free = self.may_build_inline();
        self.inline_running += usize::from(free);
        free
    }

    /// Returns an inline permit.
    pub fn inline_done(&mut self) {
        self.inline_running = self.inline_running.saturating_sub(1);
    }

    /// Releases a slot a sandbox held: it is recycled once its retirement is confirmed and its
    /// VMM has exited, each told now or later.
    pub fn release(
        &mut self,
        slot: T,
        retired: bool,
        exited: bool,
        now: Instant,
    ) -> Option<ReleaseTicket> {
        if retired && exited {
            self.clean.push_back(slot);
            return None;
        }
        let ticket = ReleaseTicket(self.next_ticket);
        self.next_ticket += 1;
        self.released.insert(
            ticket,
            Released {
                slot,
                at: now,
                retired,
                exited,
            },
        );
        Some(ticket)
    }

    /// The egress worker said the slot's admission is retired. Answers whether the slot is to be
    /// recycled now.
    pub fn retired(&mut self, ticket: ReleaseTicket) -> bool {
        self.mark(ticket, |released| released.retired = true)
    }

    /// The slot's VMM exited. Answers whether the slot is to be recycled now.
    pub fn exited(&mut self, ticket: ReleaseTicket) -> bool {
        self.mark(ticket, |released| released.exited = true)
    }

    fn mark(&mut self, ticket: ReleaseTicket, set: impl FnOnce(&mut Released<T>)) -> bool {
        let Some(released) = self.released.get_mut(&ticket) else {
            return false;
        };
        set(released);
        if !(released.retired && released.exited) {
            return false;
        }
        if let Some(released) = self.released.remove(&ticket) {
            self.clean.push_back(released.slot);
        }
        true
    }

    /// The tickets of the released slots that waited in vain since the last call: nothing is to
    /// be reported of them any more.
    pub fn take_given_up(&mut self) -> Vec<ReleaseTicket> {
        std::mem::take(&mut self.given_up)
    }

    /// Queues a slot for paced destruction.
    pub fn doom(&mut self, slot: T, why: Doom) {
        NET_METRICS.slot_doomed(why);
        self.doomed.push_back(slot);
    }

    /// Queues a link of no slot for paced removal.
    pub fn stray(&mut self, tap: IfName, now: Instant) {
        self.strays
            .insert((now, self.next_stray), Stray { tap, tries: 0 });
        self.next_stray += 1;
    }

    /// The link of a [`Work::Remove`] did not go: it is removed again later.
    pub fn stray_stays(&mut self, stray: Stray, now: Instant) {
        let last = REMOVE_AGAIN.len() - 1;
        let wait = REMOVE_AGAIN[usize::try_from(stray.tries).unwrap_or(last).min(last)];
        let again = Stray {
            tries: stray.tries.saturating_add(1),
            ..stray
        };
        self.strays.insert((now + wait, self.next_stray), again);
        self.next_stray += 1;
    }

    /// What a refill worker does next, `busy` where starts run or ran just now: a recycle before
    /// all else, whatever the pace, since it is the cheapest slot there is; then the queue of a
    /// slot an earlier process left, a build, and at last one destruction.
    pub fn next_work(&mut self, now: Instant, busy: bool) -> Work<T> {
        let makes_way = self.makes_way(now, busy);
        self.relax(now);
        self.give_up(now);
        self.spent_until = self.spent_until.filter(|until| *until > now);
        let mut bound = self.spent_until.map(|until| until - now);
        let sooner = |bound: &mut Option<Duration>, wait: Duration| {
            *bound = Some(bound.map_or(wait, |bound| bound.min(wait)));
        };
        if self.spent_until.is_none() {
            while let Some(slot) = self.clean.pop_front() {
                if self.supply() < self.settings.high_watermark {
                    self.recycling += 1;
                    return Work::Recycle(slot);
                }
                self.doom(slot, Doom::NoRoom);
            }
        }
        let beside_starts = makes_way && self.ready.len() >= self.settings.urgent_floor();
        if let Some(at) = self.attachable(now) {
            match self.pace.wait(now, beside_starts) {
                Some(wait) => sooner(&mut bound, wait),
                None => {
                    if let Some(attaching) = self.attaching.remove(at) {
                        self.building += 1;
                        return Work::Attach(attaching, self.pace.begin());
                    }
                }
            }
        } else if let Some(wait) = self.attachable_in(now) {
            sooner(&mut bound, wait);
        }
        if self.is_short() && self.spent_until.is_none() {
            let wait = self.backoff.wait(now);
            match wait.or_else(|| self.pace.wait(now, beside_starts)) {
                Some(wait) => sooner(&mut bound, wait),
                None => {
                    self.building += 1;
                    return Work::Build(self.pace.begin());
                }
            }
        }
        match self.destroy_wait(now, makes_way) {
            Some(wait) if wait.is_zero() => {
                if let Some(work) = self.next_destroyed(now) {
                    self.destroying = true;
                    self.last_destroy = Some(now);
                    return work;
                }
            }
            Some(wait) => sooner(&mut bound, wait),
            None => {}
        }
        if let Some(oldest) = self.released.values().next() {
            sooner(&mut bound, left(oldest.at, RELEASE_READY, now));
        }
        if self.ready.len() > self.settings.low_watermark
            || self.target > self.settings.low_watermark
        {
            let moved = self.moved.unwrap_or(now);
            sooner(&mut bound, left(moved, TARGET_RELAX, now));
        }
        Work::Idle(bound)
    }

    /// The first slot whose queue may be attached now.
    fn attachable(&self, now: Instant) -> Option<usize> {
        let due = |slot: &Attaching<T>| slot.not_before.is_none_or(|at| at <= now);
        self.attaching.iter().position(due)
    }

    fn attachable_in(&self, now: Instant) -> Option<Duration> {
        let waits = self.attaching.iter().filter_map(|slot| slot.not_before);
        waits.min().map(|at| at.saturating_duration_since(now))
    }

    fn next_destroyed(&mut self, now: Instant) -> Option<Work<T>> {
        if let Some(slot) = self.doomed.pop_front() {
            return Some(Work::Destroy(slot));
        }
        let first = self.strays.first_entry()?;
        (first.key().0 <= now).then(|| Work::Remove(first.remove()))
    }

    /// How long until the next destruction, one at a time and [`DESTROY_PACE`] apart, and beside
    /// starts only where more than [`DESTROY_URGENT`] wait; none where none is to come, or one
    /// runs, whose end is told.
    fn destroy_wait(&self, now: Instant, makes_way: bool) -> Option<Duration> {
        let first_stray = self.strays.keys().next().map(|(at, _)| *at);
        if self.destroying || (self.doomed.is_empty() && first_stray.is_none()) {
            return None;
        }
        let due = match first_stray {
            Some(at) if self.doomed.is_empty() => at.saturating_duration_since(now),
            _ => Duration::ZERO,
        };
        let paced = self
            .last_destroy
            .map_or(Duration::ZERO, |at| left(at, DESTROY_PACE, now));
        let waiting = self.doomed.len() + self.strays.len();
        let starts = if makes_way && waiting <= DESTROY_URGENT {
            DESTROY_PACE
        } else {
            Duration::ZERO
        };
        Some(due.max(paced).max(starts))
    }

    /// Whether another worker would find work now, as far as the counts alone tell: whoever took
    /// some wakes the next worker then, so an event wakes one and work that lasts wakes them all.
    pub fn has_more(&self) -> bool {
        let may_make = self.spent_until.is_none();
        (may_make && (!self.clean.is_empty() || self.is_short()))
            || !self.attaching.is_empty()
            || (!self.destroying && !(self.doomed.is_empty() && self.strays.is_empty()))
    }

    /// Destroys the released slots that wait too long, or too many: what they wait for may never
    /// come. Those that wait for a worker alone go last, and only for being too many.
    fn give_up(&mut self, now: Instant) {
        while let Some((ticket, oldest)) = self.released.first_key_value() {
            let ticket = *ticket;
            let why = if now.saturating_duration_since(oldest.at) >= RELEASE_READY {
                Doom::Late
            } else if self.released() > self.settings.released_most() {
                Doom::TooMany
            } else {
                return;
            };
            if let Some(released) = self.released.remove(&ticket) {
                self.given_up.push(ticket);
                self.doom(released.slot, why);
            }
        }
        while self.clean.len() > self.settings.released_most() {
            if let Some(slot) = self.clean.pop_front() {
                self.doom(slot, Doom::TooMany);
            }
        }
    }

    /// After [`TARGET_RELAX`] with nothing taken and nothing back, the target returns to the low
    /// watermark and the ready slots past it are destroyed, oldest first. Until then what came
    /// back stays, up to the high watermark: the next create needs it.
    fn relax(&mut self, now: Instant) {
        let moved = *self.moved.get_or_insert(now);
        if now.saturating_duration_since(moved) < TARGET_RELAX {
            return;
        }
        self.target = self.settings.low_watermark;
        while self.ready.len() > self.target {
            match self.ready.pop_front() {
                Some(slot) => self.doom(slot, Doom::Surplus),
                None => break,
            }
        }
    }

    /// A build finished in `took`: the slot is stocked. Answers the failures it ends, where there
    /// were any.
    pub fn built(
        &mut self,
        ticket: BuildTicket,
        slot: T,
        took: Duration,
        now: Instant,
    ) -> Option<Told> {
        self.building = self.building.saturating_sub(1);
        self.pace.built(ticket, took, now);
        self.ready.push_back(slot);
        self.backoff.succeeded(now)
    }

    /// A build failed: the next waits. Answers what is to be told of it.
    pub fn build_failed(&mut self, ticket: BuildTicket, now: Instant) -> Option<Told> {
        self.building = self.building.saturating_sub(1);
        self.pace.end(ticket);
        self.backoff.failed(now)
    }

    /// A build found the pools spent and gave up: no build begins before [`SlotStock::swept`], or
    /// [`SPENT_RECHECK`].
    pub fn build_waits(&mut self, ticket: BuildTicket, now: Instant) {
        self.building = self.building.saturating_sub(1);
        self.pace.end(ticket);
        self.spent_until = Some(now + SPENT_RECHECK);
    }

    /// A slot's queue is attached: the slot is stocked.
    pub fn attached(&mut self, ticket: BuildTicket, slot: T, took: Duration, now: Instant) {
        self.building = self.building.saturating_sub(1);
        self.pace.built(ticket, took, now);
        self.ready.push_back(slot);
    }

    /// A slot's queue was not attached. Where another process still holds it (`held`), it is tried
    /// again shortly, [`ATTACH_TRIES`] times in all; then, and for any other reason, the slot is
    /// destroyed.
    pub fn attach_failed(
        &mut self,
        ticket: BuildTicket,
        attaching: Attaching<T>,
        held: bool,
        now: Instant,
    ) {
        self.building = self.building.saturating_sub(1);
        self.pace.end(ticket);
        let tries = attaching.tries + 1;
        if held && tries < ATTACH_TRIES {
            self.attaching.push_back(Attaching {
                tries,
                not_before: Some(now + ATTACH_AGAIN),
                ..attaching
            });
        } else {
            self.doom(attaching.slot, Doom::NotAttached);
        }
    }

    /// A recycle stocked the slot again.
    pub fn recycled(&mut self, slot: T, now: Instant) {
        self.recycling = self.recycling.saturating_sub(1);
        self.moved = Some(now);
        self.ready.push_back(slot);
    }

    /// A recycle found the pools spent while generations come back: the slot waits first in line
    /// for [`SlotStock::swept`], or [`SPENT_RECHECK`].
    pub fn recycle_waits(&mut self, slot: T, now: Instant) {
        self.recycling = self.recycling.saturating_sub(1);
        self.clean.push_front(slot);
        self.spent_until = Some(now + SPENT_RECHECK);
    }

    /// A recycle failed: the slot is destroyed.
    pub fn recycle_failed(&mut self, slot: T) {
        self.recycling = self.recycling.saturating_sub(1);
        self.doom(slot, Doom::NotRecycled);
    }

    /// Generations came back to the pools.
    pub fn swept(&mut self) {
        self.spent_until = None;
    }

    /// The destruction of a [`Work::Destroy`] or [`Work::Remove`] ended, however it did.
    pub fn destroyed(&mut self) {
        self.destroying = false;
    }

    /// Every slot of the stock with what the next process does with it, for the record of a stop.
    pub fn drain(&mut self) -> Drained<T> {
        let attaching = self.attaching.drain(..).map(|attaching| attaching.slot);
        let ready = self.ready.drain(..).chain(attaching).collect();
        let waiting = std::mem::take(&mut self.released);
        let released = self.clean.drain(..).map(|slot| (None, slot));
        let released = released.chain(
            waiting
                .into_iter()
                .map(|(ticket, released)| (Some(ticket), released.slot)),
        );
        Drained {
            ready,
            released: released.collect(),
            doomed: self.doomed.drain(..).collect(),
        }
    }
}

/// The slots of a stock that stops.
#[derive(Debug, PartialEq, Eq)]
pub struct Drained<T> {
    /// The ready ones, and those that would be.
    pub ready: Vec<T>,
    /// The released ones, each with its ticket where it still waits for something.
    pub released: Vec<(Option<ReleaseTicket>, T)>,
    /// Those queued for destruction.
    pub doomed: Vec<T>,
}

fn left(since: Instant, most: Duration, now: Instant) -> Duration {
    most.saturating_sub(now.saturating_duration_since(since))
}

#[cfg(test)]
#[path = "stock.test.rs"]
mod tests;
