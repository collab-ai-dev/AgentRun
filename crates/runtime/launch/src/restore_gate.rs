//! The restore gate: it bounds the restores a node holds, running or waiting for a place of the
//! starts lane.
//!
//! - A restore the control plane sends takes a place for its whole run; past the bound it is
//!   answered as retryable capacity before it writes a record, and placed elsewhere.
//! - A fork child (its coordinator named this node) waits for a place; while a child waits the
//!   gate refuses a restore, so restores that can go elsewhere never starve children placed here.
//! - A take that waits for its guest takes a place without waiting: capacity past it.
//! - A resume, a rollback and a fork source are not counted.
//!
//! The gate is a state machine: it never waits. A child that must wait gets a ticket, and the
//! place a [`RestoreGate::leave`] frees is handed to the oldest waiting child, whose owner then
//! wakes it.

use std::collections::VecDeque;

use crate::error::{Result, invalid};
use crate::refusal::Refusal;

/// The detail prefix of a refusal by the restore gate.
pub const RESTORE_GATE_FULL: &str = "RESTORE_GATE_FULL";

/// What asks the gate for a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GateEntry {
    /// A restore the control plane sent: refused while the gate is full or a child waits.
    Restore,
    /// A take that waits for its guest (frozen stock, or an application restart): refused
    /// while the gate is full.
    Take,
}

/// A place in the gate. It is given back once, by [`RestoreGate::leave`], which consumes it.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct GatePlace {
    id: u64,
}

impl GatePlace {
    /// The place's number, unique within one gate.
    pub const fn id(&self) -> u64 {
        self.id
    }
}

/// A fork child waiting for a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChildTicket {
    id: u64,
}

impl ChildTicket {
    /// The ticket's number, unique within one gate.
    pub const fn id(&self) -> u64 {
        self.id
    }
}

/// What a fork child gets when it asks for a place.
#[derive(Debug, PartialEq, Eq, Hash)]
pub enum ChildEntry {
    /// A place, at once.
    Placed(GatePlace),
    /// A ticket: the child waits until a place is handed to it.
    Waiting(ChildTicket),
}

/// A place handed to a waiting child.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Handoff {
    /// The child's ticket.
    pub ticket: ChildTicket,
    /// Its place.
    pub place: GatePlace,
}

/// The restore gate.
#[derive(Debug)]
pub struct RestoreGate {
    limit: u64,
    held: u64,
    waiting: VecDeque<ChildTicket>,
    next_id: u64,
}

impl RestoreGate {
    /// A gate of `max_concurrent_restores` places, at least 1.
    pub fn new(max_concurrent_restores: u64) -> Result<Self> {
        if max_concurrent_restores == 0 {
            return invalid("max_concurrent_restores", "at least 1");
        }
        Ok(RestoreGate {
            limit: max_concurrent_restores,
            held: 0,
            waiting: VecDeque::new(),
            next_id: 1,
        })
    }

    /// The bound.
    pub const fn limit(&self) -> u64 {
        self.limit
    }

    /// The places held.
    pub const fn held(&self) -> u64 {
        self.held
    }

    /// The children waiting.
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    fn mint(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn place(&mut self) -> GatePlace {
        self.held += 1;
        GatePlace { id: self.mint() }
    }

    /// A place for a restore or a waiting take, or a retryable capacity refusal.
    pub fn try_enter(&mut self, entry: GateEntry) -> std::result::Result<GatePlace, Refusal> {
        if self.held >= self.limit {
            return Err(Refusal::capacity(format!(
                "{RESTORE_GATE_FULL}: {} restores held, at most {}",
                self.held, self.limit
            )));
        }
        if entry == GateEntry::Restore && !self.waiting.is_empty() {
            return Err(Refusal::capacity(format!(
                "{RESTORE_GATE_FULL}: {} fork children wait for a place",
                self.waiting.len()
            )));
        }
        Ok(self.place())
    }

    /// A fork child asks for a place: it gets one at once where the gate has room and no older
    /// child waits, and a ticket otherwise.
    pub fn enter_child(&mut self) -> ChildEntry {
        if self.held < self.limit && self.waiting.is_empty() {
            return ChildEntry::Placed(self.place());
        }
        let ticket = ChildTicket { id: self.mint() };
        self.waiting.push_back(ticket);
        ChildEntry::Waiting(ticket)
    }

    /// A waiting child gives up its ticket (its deadline passed): whether it was waiting.
    pub fn cancel_child(&mut self, ticket: ChildTicket) -> bool {
        let before = self.waiting.len();
        self.waiting.retain(|waiting| *waiting != ticket);
        self.waiting.len() != before
    }

    /// Gives a place back. Where a child waits, the place goes to the oldest one, and the
    /// handoff names it.
    pub fn leave(&mut self, place: GatePlace) -> Option<Handoff> {
        let GatePlace { .. } = place;
        self.held = self.held.saturating_sub(1);
        if self.held < self.limit {
            let ticket = self.waiting.pop_front()?;
            return Some(Handoff {
                ticket,
                place: self.place(),
            });
        }
        None
    }
}

#[cfg(test)]
#[path = "restore_gate.test.rs"]
mod tests;
