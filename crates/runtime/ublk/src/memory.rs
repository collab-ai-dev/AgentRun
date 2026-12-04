//! A memory device: one read-only device for each set of generations, shared by every restore
//! that maps them, founded by its first member and stopped when its last leaves.

use std::collections::BTreeSet;
use std::time::Duration;

use crate::error::{EndedSnafu, Result};

/// When the read-ahead is set again after a device started for its restore is presented: the
/// host's tuning may still set a new disk's.
pub const READ_AHEAD_AGAIN: [Duration; 4] = [
    Duration::from_millis(25),
    Duration::from_millis(100),
    Duration::from_millis(400),
    Duration::from_millis(1600),
];

/// Where a shared device stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceState {
    /// It serves its members, and a start may join it.
    Presented,
    /// It ended: its members are told before its record's last write and before its stop, and
    /// no start joins it. An end is never turned back.
    Ended,
}

/// What a member's leave left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    /// Other members remain.
    Stay,
    /// The last member left: stop and delete the device.
    LastLeft,
    /// The member was not one.
    NotMember,
}

/// A memory device and its members.
#[derive(Clone, Debug)]
pub struct MemoryDevice<M> {
    key: String,
    dev_id: u32,
    founder: M,
    members: BTreeSet<M>,
    state: DeviceState,
    started_for_restore: bool,
}

impl<M: Ord + Clone> MemoryDevice<M> {
    /// A device of `key` on `dev_id`, founded by `founder` (under whose grants and tenant it
    /// reads, and whose reads alone it records). `started_for_restore` is false for a device
    /// started ahead of demand and taken.
    pub fn found(key: String, dev_id: u32, founder: M, started_for_restore: bool) -> Self {
        let mut members = BTreeSet::new();
        members.insert(founder.clone());
        MemoryDevice {
            key,
            dev_id,
            founder,
            members,
            state: DeviceState::Presented,
            started_for_restore,
        }
    }

    /// The device's key.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The device's ID.
    pub fn dev_id(&self) -> u32 {
        self.dev_id
    }

    /// The founder.
    pub fn founder(&self) -> &M {
        &self.founder
    }

    /// The members.
    pub fn members(&self) -> impl Iterator<Item = &M> {
        self.members.iter()
    }

    /// The state.
    pub fn state(&self) -> DeviceState {
        self.state
    }

    /// A start joins the device; an ended device refuses it.
    pub fn join(&mut self, member: M) -> Result<()> {
        if self.state == DeviceState::Ended {
            return EndedSnafu.fail();
        }
        self.members.insert(member);
        Ok(())
    }

    /// A member leaves.
    pub fn leave(&mut self, member: &M) -> Leave {
        if !self.members.remove(member) {
            return Leave::NotMember;
        }
        if self.members.is_empty() {
            Leave::LastLeft
        } else {
            Leave::Stay
        }
    }

    /// The device fails (a queue failed, its server ended): it ends, and answers the members to
    /// tell, each ended by its keeper. A second end tells nobody.
    pub fn end(&mut self) -> Vec<M> {
        if self.state == DeviceState::Ended {
            return Vec::new();
        }
        self.state = DeviceState::Ended;
        self.members.iter().cloned().collect()
    }

    /// When the read-ahead is set again after the first set: a device started for its restore
    /// is set again at 25, 100, 400 and 1,600 ms; one started ahead was added long before and
    /// is set once.
    pub fn read_ahead_again(&self) -> &'static [Duration] {
        if self.started_for_restore {
            &READ_AHEAD_AGAIN
        } else {
            &[]
        }
    }
}

#[cfg(test)]
#[path = "memory.test.rs"]
mod tests;
