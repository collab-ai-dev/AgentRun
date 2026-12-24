//! The take board: which nodes hold idle stock of a key, and how much of it is spoken for.
//!
//! A take asks a node before its create is placed, so it must cost nothing but that call. The
//! board is an index from the stock's key to the nodes that report any, kept beside the node view
//! and never behind its lock. A take reserves one sandbox by lowering a count of its own: two
//! takes of one instant never ask for the same one.
//!
//! What a report says replaces what the takes made of the one before it. A reservation nobody
//! gives back stays taken until then: the sandbox was handed out, or nobody knows.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use agentrun_identity::OperationId;
use agentrun_scheduling::{
    Answer, NodeKey, PressureLevel, SampleWalk, SharedMap, StockKey, UnixMs, WarmStock, stable_tie,
};
use ahash::AHashMap;

use crate::board::FaultBoard;
use crate::metrics::{PLACEMENT_METRICS, Take};
use crate::view::Pulse;

/// The nodes a take of a key looks at whole; of more, it looks at a few.
const WHOLE_WITHIN: usize = 32;
/// The nodes that can serve it a take looks at, of a key many hold.
const LOOKED_AT: usize = 8;
/// How long the takes pass over a node that did not answer one.
const SILENT_SKIP_MS: u64 = 2_000;
/// Tells a take's walk from the walks of its create.
const WALK: u64 = 3;

/// What a node holds of idle stock, and what a take ranks it by.
#[derive(Clone, Debug)]
pub struct StockView {
    /// When it was last heard.
    pub pulse: Pulse,
    /// How long after that its beat is overdue, in milliseconds: no take asks it from then on,
    /// since one it does not answer is in doubt.
    pub quiet_after_ms: u64,
    /// How long after that it is live, in milliseconds.
    pub silent_after_ms: u64,
    /// Its stock.
    pub stock: SharedMap<StockKey, WarmStock>,
    /// It drains: its stock serves no take.
    pub draining: bool,
    /// Its host pressure.
    pub pressure: PressureLevel,
    /// Its traffic is served badly.
    pub traffic_degraded: bool,
}

impl StockView {
    fn held(&self) -> impl Iterator<Item = (&StockKey, &WarmStock)> {
        self.stock
            .iter()
            .filter(|(_, stock)| stock.ready > 0 || stock.creating > 0)
    }
}

/// The idle stock of one key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StockCount {
    /// Ready to take, as last reported.
    pub ready: u64,
    /// Being built.
    pub creating: u64,
}

/// How a node answered a take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakeAnswer {
    /// It handed over a sandbox.
    Taken,
    /// It has none left of the key.
    NoneLeft,
    /// It refused this take; what it holds is as before.
    Refused,
    /// It has no room for the take now.
    Busy,
    /// It failed the take.
    Fault,
    /// It did not answer: it may have taken a sandbox.
    Unanswered,
    /// The take never reached it.
    NotSent,
}

#[derive(Debug)]
struct Slot {
    key: StockKey,
    reported: WarmStock,
    /// What is left of the ready stock.
    left: AtomicU64,
    /// Where the row stands among the holders of the key. Written only under the board's write
    /// lock.
    at: AtomicUsize,
}

/// A node as its last report showed it, less what was taken since.
#[derive(Debug)]
struct Row {
    node: NodeKey,
    view: StockView,
    /// Until when the takes pass over it. Kept by the channel: a report does not clear it.
    skip_until: Arc<AtomicU64>,
    /// A take lowered a count: the next report replaces the row even if it says the same.
    spoken_for: AtomicBool,
    /// Sorted by key.
    slots: Vec<Slot>,
}

impl Row {
    /// Whether the node can serve a take at `now`.
    fn serves(&self, now: UnixMs) -> bool {
        !self.view.draining
            && now.since(self.view.pulse.at()) < self.view.quiet_after_ms
            && now.0 >= self.skip_until.load(Ordering::Relaxed)
    }

    /// Whether a report of `view` changes nothing here.
    fn says(&self, view: &StockView) -> bool {
        !self.spoken_for.load(Ordering::Acquire)
            && self.view.quiet_after_ms == view.quiet_after_ms
            && self.view.silent_after_ms == view.silent_after_ms
            && self.view.draining == view.draining
            && self.view.pressure == view.pressure
            && self.view.traffic_degraded == view.traffic_degraded
            && (self.view.stock.is(&view.stock) || self.holds(view))
    }

    /// Whether it holds what `view` does. The age of the stock is nothing to a take.
    fn holds(&self, view: &StockView) -> bool {
        self.slots
            .iter()
            .map(|slot| (&slot.key, slot.reported.ready, slot.reported.creating))
            .eq(view
                .held()
                .map(|(key, stock)| (key, stock.ready, stock.creating)))
    }
}

/// A row in the list of a key's holders, and which of its slots is the key's.
#[derive(Clone, Debug)]
struct Holder {
    row: Arc<Row>,
    slot: usize,
}

impl Holder {
    fn slot(&self) -> &Slot {
        &self.row.slots[self.slot]
    }
}

#[derive(Debug)]
struct Channel {
    pulse: Pulse,
    skip_until: Arc<AtomicU64>,
    row: Option<Arc<Row>>,
}

#[derive(Debug, Default)]
struct Inner {
    /// The nodes a channel is open to.
    channels: AHashMap<NodeKey, Channel>,
    /// The rows that hold a key, for each key; no list is empty.
    holders: AHashMap<StockKey, Vec<Holder>>,
}

impl Inner {
    fn index(&mut self, row: &Arc<Row>) {
        for (index, slot) in row.slots.iter().enumerate() {
            let list = self.holders.entry(slot.key.clone()).or_default();
            slot.at.store(list.len(), Ordering::Relaxed);
            list.push(Holder {
                row: Arc::clone(row),
                slot: index,
            });
        }
    }

    /// Takes the row out of the lists it is in. The last of a list moves into its place, so
    /// nothing is searched for.
    fn unindex(&mut self, row: &Arc<Row>) {
        for slot in &row.slots {
            let Some(list) = self.holders.get_mut(&slot.key) else {
                continue;
            };
            let at = slot.at.load(Ordering::Relaxed);
            if !list.get(at).is_some_and(|held| Arc::ptr_eq(&held.row, row)) {
                continue;
            }
            list.swap_remove(at);
            if let Some(moved) = list.get(at) {
                moved.slot().at.store(at, Ordering::Relaxed);
            }
            if list.is_empty() {
                self.holders.remove(&slot.key);
            }
        }
    }
}

/// One sandbox of a node's idle stock, kept for one take until its answer is told with
/// [`TakeBoard::answered`]. Dropped before that, it stays taken.
#[derive(Debug)]
pub struct Reservation {
    holder: Holder,
}

impl Reservation {
    /// The node to ask.
    pub fn node(&self) -> &NodeKey {
        &self.holder.row.node
    }

    /// The key to ask for.
    pub fn key(&self) -> &StockKey {
        &self.holder.slot().key
    }
}

/// The take board: one per replica, read by every take and written by whoever applies reports.
#[derive(Debug, Default)]
pub struct TakeBoard(RwLock<Inner>);

impl TakeBoard {
    /// An empty board.
    pub fn new() -> Self {
        TakeBoard::default()
    }

    fn read(&self) -> RwLockReadGuard<'_, Inner> {
        self.0.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, Inner> {
        self.0.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// A channel to `node` opened, whose reader stamps `pulse`: what an earlier one said is gone.
    pub fn open(&self, node: NodeKey, pulse: Pulse) {
        let mut inner = self.write();
        let channel = Channel {
            pulse,
            skip_until: Arc::default(),
            row: None,
        };
        if let Some(row) = inner
            .channels
            .insert(node, channel)
            .and_then(|before| before.row)
        {
            inner.unindex(&row);
        }
    }

    /// The channel to `node` ended: nothing is taken there.
    pub fn withdraw(&self, node: &NodeKey) {
        let mut inner = self.write();
        if let Some(row) = inner.channels.remove(node).and_then(|channel| channel.row) {
            inner.unindex(&row);
        }
    }

    /// `node` reported `view`. One of a channel that is not the node's current one changes
    /// nothing, and one that says what the last one did takes no write lock: the node's pulse
    /// alone keeps it fresh.
    pub fn publish(&self, node: &NodeKey, view: StockView) {
        let is_current = |channel: &&Channel| channel.pulse.is(&view.pulse);
        {
            let inner = self.read();
            let Some(channel) = inner.channels.get(node).filter(is_current) else {
                return;
            };
            match &channel.row {
                Some(row) if row.says(&view) => return,
                None if view.held().next().is_none() => return,
                _ => {}
            }
        }
        let mut inner = self.write();
        let Some(channel) = inner.channels.get(node).filter(is_current) else {
            return;
        };
        let slots: Vec<Slot> = view
            .held()
            .map(|(key, stock)| Slot {
                key: key.clone(),
                reported: *stock,
                left: AtomicU64::new(stock.ready),
                at: AtomicUsize::new(0),
            })
            .collect();
        let row = (!slots.is_empty()).then(|| {
            Arc::new(Row {
                node: node.clone(),
                view,
                skip_until: Arc::clone(&channel.skip_until),
                spoken_for: AtomicBool::new(false),
                slots,
            })
        });
        if let Some(before) = channel.row.clone() {
            inner.unindex(&before);
        }
        if let Some(row) = &row {
            inner.index(row);
        }
        if let Some(channel) = inner.channels.get_mut(node) {
            channel.row = row;
        }
    }

    /// Reserves a sandbox of `key` for the take of `operation` at the best node that holds one
    /// and is not among `asked`: traffic served first, then the fewest recent faults, then the
    /// lowest pressure, then the operation's own order.
    pub fn reserve(
        &self,
        faults: &FaultBoard,
        key: &StockKey,
        operation: &OperationId,
        asked: &[NodeKey],
        now: UnixMs,
    ) -> Option<Reservation> {
        let inner = self.read();
        let list = inner.holders.get(key)?;
        let enough = if list.len() > WHOLE_WITHIN {
            LOOKED_AT
        } else {
            list.len()
        };
        loop {
            let (_, holder) = SampleWalk::new(operation, WALK, list.len())
                .filter_map(|at| list.get(at))
                .filter(|holder| {
                    holder.slot().left.load(Ordering::Acquire) > 0
                        && holder.row.serves(now)
                        && !asked.contains(&holder.row.node)
                })
                .take(enough)
                .map(|holder| {
                    let row = &holder.row;
                    let (_, band) = faults.look(&row.node, &[], 0, now);
                    let rank = (
                        row.view.traffic_degraded,
                        band,
                        row.view.pressure,
                        stable_tie(operation, &row.node.node_id),
                    );
                    (rank, holder)
                })
                .min_by(|(a, _), (b, _)| a.cmp(b))?;
            // Lost to another take, its count was zero: the next walk passes over it.
            let took =
                holder
                    .slot()
                    .left
                    .fetch_update(Ordering::AcqRel, Ordering::Acquire, |left| {
                        left.checked_sub(1)
                    });
            if took.is_ok() {
                holder.row.spoken_for.store(true, Ordering::Release);
                return Some(Reservation {
                    holder: holder.clone(),
                });
            }
        }
    }

    /// What the node of `reservation` answered at `now`: what it says of the stock, and of the
    /// node to `faults`.
    pub fn answered(
        &self,
        faults: &FaultBoard,
        reservation: Reservation,
        answer: TakeAnswer,
        now: UnixMs,
    ) {
        let Holder { row, .. } = &reservation.holder;
        let left = &reservation.holder.slot().left;
        // Of the row it was reserved at: a report that came since knows better.
        let (counted, says) = match answer {
            TakeAnswer::Taken => (Take::Taken, Some(Answer::Taken)),
            TakeAnswer::NoneLeft => {
                left.store(0, Ordering::Release);
                (Take::Refused, None)
            }
            TakeAnswer::Refused => (Take::Refused, None),
            TakeAnswer::Busy => (Take::Refused, Some(Answer::TakeBusy)),
            TakeAnswer::Fault => (Take::Refused, Some(Answer::TakeFault)),
            TakeAnswer::Unanswered => {
                row.skip_until
                    .fetch_max(now.plus(SILENT_SKIP_MS).0, Ordering::Relaxed);
                (Take::Unanswered, Some(Answer::TakeFault))
            }
            TakeAnswer::NotSent => {
                left.fetch_add(1, Ordering::AcqRel);
                (Take::Refunded, None)
            }
        };
        PLACEMENT_METRICS.takes_total.with(counted).inc();
        if let Some(says) = says {
            faults.weigh(&row.node, says, &[], 0, now);
        }
    }

    /// The stock of `key` the live, undrained nodes last reported.
    pub fn count(&self, key: &StockKey, now: UnixMs) -> StockCount {
        let mut count = StockCount::default();
        self.each(key, now, |holder| {
            if holder.row.view.draining {
                return;
            }
            let reported = holder.slot().reported;
            count.ready = count.ready.saturating_add(reported.ready);
            count.creating = count.creating.saturating_add(reported.creating);
        });
        count
    }

    /// The live nodes that report any stock of `key`, in the order of their keys. One that drains
    /// is among them: nobody takes what it holds, so it has to be found to be ended.
    pub fn nodes(&self, key: &StockKey, now: UnixMs) -> Vec<NodeKey> {
        let mut nodes = Vec::new();
        self.each(key, now, |holder| nodes.push(holder.row.node.clone()));
        nodes.sort_unstable();
        nodes
    }

    /// Runs `with` for each holder of `key` a report of which counts at `now`.
    fn each(&self, key: &StockKey, now: UnixMs, mut with: impl FnMut(&Holder)) {
        let inner = self.read();
        for holder in inner.holders.get(key).into_iter().flatten() {
            let view = &holder.row.view;
            if now.since(view.pulse.at()) < view.silent_after_ms {
                with(holder);
            }
        }
    }

    /// The ready stock of `key` taken at each node since its last report: where a take left the
    /// stock short before any report says so.
    pub fn taken(&self, key: &StockKey) -> AHashMap<NodeKey, u64> {
        let inner = self.read();
        inner
            .holders
            .get(key)
            .into_iter()
            .flatten()
            .filter_map(|holder| {
                let slot = holder.slot();
                let left = slot.left.load(Ordering::Acquire);
                let taken = slot.reported.ready.saturating_sub(left);
                (taken > 0).then(|| (holder.row.node.clone(), taken))
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "takes.test.rs"]
mod tests;
