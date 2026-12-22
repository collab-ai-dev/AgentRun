//! A consumer of one node's facts: the opening inventory, state reports and, on a fact stream,
//! roster deltas, each checked against the node and incarnation dialled.
//!
//! A consumer decodes nothing before the opening inventory; an inventory of another node or
//! incarnation is refused, and so is an inventory older than the one held. `sequence` rises
//! strictly on a fact stream; a frame that does not advance it is refused.

use std::sync::Arc;

use crate::node::v1 as facts;
use agentrun_scheduling::NodeKey;
use snafu::ensure;

use crate::codec::{FactPayload, inflate};
use crate::error::{FencedSnafu, Result, malformed};
use crate::inventory::Inventory;
use crate::roster::{RosterOutcome, RosterView};
use crate::state::{Changes, Dictionaries, Gap, NodeState, ReportOutcome};

/// What a fact did to the consumer.
#[derive(Clone, Debug, PartialEq)]
pub enum FactEvent {
    /// An inventory was applied; `catalog_changed` drops the state until a full report.
    Inventory {
        /// The inventory.
        inventory: Arc<Inventory>,
        /// The first inventory of the stream.
        opening: bool,
    },
    /// A state report was applied.
    State(Changes),
    /// A state report did not apply: the consumer asks for a full report.
    Gap(Gap),
    /// A roster delta was read.
    Roster(RosterOutcome),
}

/// A node's inventory and state at one instant.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// The inventory, once one arrived.
    pub inventory: Option<Arc<Inventory>>,
    /// The state; not initialized until a full report.
    pub state: NodeState,
}

impl Facts {
    /// Whether they name the node's room: an inventory, and a full report under its catalog.
    pub fn is_open(&self) -> bool {
        self.inventory.is_some() && self.state.is_initialized()
    }
}

/// The facts of one node, as one stream delivers them.
#[derive(Clone, Debug)]
pub struct FactConsumer {
    expected: NodeKey,
    last_sequence: Option<u64>,
    inventory: Option<Arc<Inventory>>,
    state: NodeState,
    dictionaries: Dictionaries,
    roster: Option<RosterView>,
    reads_roster: bool,
}

impl FactConsumer {
    /// A consumer of the node `expected`; `reads_roster` for a fact stream, not for the
    /// placement channel.
    pub fn new(expected: NodeKey, reads_roster: bool) -> Self {
        FactConsumer {
            expected,
            last_sequence: None,
            inventory: None,
            state: NodeState::new(),
            dictionaries: Dictionaries::default(),
            roster: None,
            reads_roster,
        }
    }

    /// The node dialled.
    pub fn node(&self) -> &NodeKey {
        &self.expected
    }

    /// The inventory, once the opening one arrived.
    pub fn inventory(&self) -> Option<&Arc<Inventory>> {
        self.inventory.as_ref()
    }

    /// The applied state.
    pub fn state(&self) -> &NodeState {
        &self.state
    }

    /// What the stream made of the node so far, to hand on: it shares the consumer's state and
    /// stays as it is.
    pub fn facts(&self) -> Facts {
        Facts {
            inventory: self.inventory.clone(),
            state: self.state.clone(),
        }
    }

    /// The roster, on a fact stream once a reset arrived.
    pub fn roster(&self) -> Option<&RosterView> {
        self.roster.as_ref()
    }

    /// Whether the stream has delivered its opening frames: the inventory, a full report and,
    /// on a fact stream, a roster reset. Capacity never reported is not known to be free.
    pub fn is_open(&self) -> bool {
        self.inventory.is_some()
            && self.state.is_initialized()
            && (!self.reads_roster || self.roster.as_ref().is_some_and(RosterView::is_initialized))
    }

    /// Accepts one frame of a fact stream.
    pub fn accept(&mut self, fact: &facts::NodeFact) -> Result<FactEvent> {
        if self.last_sequence.is_some_and(|last| fact.sequence <= last) {
            return malformed("node fact", "a sequence that does not rise");
        }
        self.last_sequence = Some(fact.sequence);
        let payload = match &fact.payload {
            None => return malformed("node fact", "no payload"),
            Some(facts::node_fact::Payload::Inventory(inventory)) => {
                FactPayload::inventory(inventory.clone())
            }
            Some(facts::node_fact::Payload::State(report)) => FactPayload::state(report.clone()),
            Some(facts::node_fact::Payload::Roster(delta)) => FactPayload::roster(delta.clone()),
            Some(facts::node_fact::Payload::Compressed(compressed)) => inflate(compressed)?,
        };
        self.apply(&payload)
    }

    /// Applies one payload; the placement channel checks its own sequence.
    pub fn apply(&mut self, payload: &FactPayload) -> Result<FactEvent> {
        match payload {
            FactPayload::Inventory(wire) => self.apply_inventory(wire),
            FactPayload::State(report) => {
                let Some(inventory) = &self.inventory else {
                    return malformed("state report", "before the opening inventory");
                };
                match self
                    .state
                    .apply(report, &inventory.catalog, &mut self.dictionaries)?
                {
                    ReportOutcome::Applied(changes) => Ok(FactEvent::State(changes)),
                    ReportOutcome::Gap(why) => Ok(FactEvent::Gap(why)),
                }
            }
            FactPayload::Roster(delta) => {
                if !self.reads_roster {
                    return malformed("roster delta", "on a stream that carries no roster");
                }
                let Some(inventory) = &self.inventory else {
                    return malformed("roster delta", "before the opening inventory");
                };
                let roster = self
                    .roster
                    .get_or_insert_with(|| RosterView::new(inventory.tag));
                Ok(FactEvent::Roster(
                    roster.apply(delta, &mut self.dictionaries.tenants)?,
                ))
            }
        }
    }

    fn apply_inventory(&mut self, wire: &facts::NodeInventory) -> Result<FactEvent> {
        let inventory = Inventory::decode(wire, Some(&self.expected))?;
        let opening = self.inventory.is_none();
        if let Some(held) = &self.inventory {
            ensure!(
                inventory.revision >= held.revision,
                FencedSnafu {
                    what: "inventory older than the one held"
                }
            );
            if inventory.catalog != held.catalog {
                // Occupancies decode by the catalog: the state waits for a full report.
                self.state.reset();
            }
        }
        let inventory = Arc::new(inventory);
        self.inventory = Some(Arc::clone(&inventory));
        Ok(FactEvent::Inventory { inventory, opening })
    }

    /// Drops the state after a gap: the next report must be full.
    pub fn drop_state(&mut self) {
        self.state.reset();
    }
}

#[cfg(test)]
#[path = "consumer.test.rs"]
mod tests;
