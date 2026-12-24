//! Between a channel's reader and the view: the reader applies its node's reports to a state of
//! its own, with no lock, and leaves what they made in the node's slot; one task moves the slots
//! into the view, one node for each lock.
//!
//! A slot holds the newest state and nothing older. While the view is busy a node's reports fold
//! into one, so the work waiting is bounded by the nodes and not by what they send.

use std::sync::Arc;

use agentrun_fact_wire::{FactConsumer, FactEvent, FactPayload, Facts, Gap};
use agentrun_scheduling::{NodeKey, UnixMs};
use parking_lot::Mutex;
use tokio::sync::mpsc;

use crate::error::{ChannelEndedSnafu, FactsSnafu, Result};
use crate::view::{DEFAULT_BEAT_MS, Pulse};
use snafu::ResultExt;

/// What a channel's reader made of its node's facts since the view last took them.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The facts as they stand.
    pub facts: Facts,
    /// An inventory is among them: what was remembered of the node's refusals ends.
    pub inventory: bool,
    /// A full report is among them.
    pub full: bool,
    /// The node's capacity count began again: no revision it named before is ever reached.
    pub fell: bool,
}

impl Update {
    /// `newer`, what the same reader made next, over this one.
    pub fn then(self, newer: Update) -> Update {
        Update {
            facts: newer.facts,
            inventory: self.inventory || newer.inventory,
            full: self.full || newer.full,
            fell: self.fell || newer.fell,
        }
    }
}

/// What a reader does with one payload.
#[expect(
    clippy::large_enum_variant,
    reason = "it goes from the reader into the slot at once, and is mostly an update"
)]
#[derive(Debug)]
pub enum Read {
    /// The view takes this.
    Update(Update),
    /// A gap: the node is asked for a full report, and the view keeps the last state.
    Resync(Gap),
    /// A gap the node was asked about: its full report is on its way.
    Waiting,
}

/// Reads the facts of one channel.
#[derive(Clone, Debug)]
pub struct FactReader {
    consumer: FactConsumer,
    silent_beats: u64,
    /// Since when the state has a gap no full report closed.
    gap_since: Option<UnixMs>,
    /// The capacity revision of the last report.
    revision: u64,
}

impl FactReader {
    /// A reader of a new channel to `node`, which is silent after `silent_beats` beats.
    pub fn new(node: NodeKey, silent_beats: u32) -> Self {
        FactReader {
            consumer: FactConsumer::new(node, false),
            silent_beats: u64::from(silent_beats.max(1)),
            gap_since: None,
            revision: 0,
        }
    }

    /// Reads one payload at `now`. An error ends the channel: a malformed payload, a report that
    /// fails the scheduler's checks, or a gap the node did not close within its silent beats.
    pub fn read(&mut self, payload: &FactPayload, now: UnixMs) -> Result<Read> {
        let mut update = match self.consumer.apply(payload).context(FactsSnafu)? {
            FactEvent::Inventory { .. } => Update {
                inventory: true,
                ..Update::default()
            },
            FactEvent::State(changes) => Update {
                full: changes.full,
                ..Update::default()
            },
            FactEvent::Gap(gap) => {
                let beat_ms = self
                    .consumer
                    .inventory()
                    .map_or(DEFAULT_BEAT_MS, |inventory| inventory.beat_ms);
                let Some(since) = self.gap_since else {
                    self.gap_since = Some(now);
                    return Ok(Read::Resync(gap));
                };
                if now.since(since) >= self.silent_beats.saturating_mul(beat_ms) {
                    return self.ended();
                }
                return Ok(Read::Waiting);
            }
            // A placement channel carries no roster, and the consumer refuses one.
            FactEvent::Roster(_) => return Ok(Read::Waiting),
        };
        self.gap_since = None;
        update.facts = self.consumer.facts();
        if !update.inventory
            && let Some(inventory) = &update.facts.inventory
            && let Some(problem) = update.facts.state.check(&inventory.allocatable)
        {
            tracing::warn!(node = %self.consumer.node(), problem, "inconsistent state report");
            return self.ended();
        }
        if let Some(totals) = update.facts.state.totals() {
            update.fell = totals.capacity_revision < self.revision;
            self.revision = totals.capacity_revision;
        }
        Ok(Read::Update(update))
    }

    fn ended(&self) -> Result<Read> {
        let node = self.consumer.node().to_string();
        ChannelEndedSnafu { node }.fail()
    }
}

#[derive(Debug, Default)]
struct Waiting {
    update: Option<Update>,
    /// When the oldest of what waits arrived.
    since: UnixMs,
    /// It is in the inbox.
    queued: bool,
}

/// The slot of one channel.
#[derive(Debug)]
pub(crate) struct Slot {
    pub(crate) node: NodeKey,
    pub(crate) pulse: Pulse,
    waiting: Mutex<Waiting>,
}

/// Where slots with something in them wait for the applier: each is in it at most once.
#[derive(Clone, Debug)]
pub(crate) struct Inbox(mpsc::UnboundedSender<Arc<Slot>>);

impl Inbox {
    pub(crate) fn new() -> (Self, mpsc::UnboundedReceiver<Arc<Slot>>) {
        let (sender, receiver) = mpsc::unbounded_channel();
        (Inbox(sender), receiver)
    }
}

impl Slot {
    pub(crate) fn new(node: NodeKey, pulse: Pulse) -> Arc<Self> {
        Arc::new(Slot {
            node,
            pulse,
            waiting: Mutex::default(),
        })
    }

    /// Leaves `update`, which arrived at `now`, for the applier, over what it has not taken yet.
    pub(crate) fn put(self: &Arc<Self>, update: Update, now: UnixMs, inbox: &Inbox) {
        let queues = {
            let mut waiting = self.waiting.lock();
            waiting.update = Some(match waiting.update.take() {
                Some(older) => older.then(update),
                None => {
                    waiting.since = now;
                    update
                }
            });
            !std::mem::replace(&mut waiting.queued, true)
        };
        if queues {
            let _ = inbox.0.send(Arc::clone(self));
        }
    }

    /// Takes what waits, and since when it does.
    pub(crate) fn take(&self) -> Option<(Update, UnixMs)> {
        let mut waiting = self.waiting.lock();
        waiting.queued = false;
        waiting.update.take().map(|update| (update, waiting.since))
    }
}

#[cfg(test)]
#[path = "slot.test.rs"]
mod tests;
