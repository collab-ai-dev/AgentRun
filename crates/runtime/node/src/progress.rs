//! What moves while the control process is healthy.
//!
//! A mark is a name, what it is at and when it last moved. A step moves its mark as it begins,
//! and inside long work after each item. A step that waits on purpose moves it at each try, so a
//! store that refuses writes for an hour is no stall, and a call that never comes back is one.
//! Only what a restart of the process helps has a mark: a sweep that kills thousands of
//! sandboxes takes long, and a guest that does not answer is no better off after a restart.

use std::time::{Duration, Instant};

use ahash::AHashMap;
use parking_lot::Mutex;

/// The start's walk through its steps.
pub const START: &str = "start step";
/// The recovery: the inventory and what the node does before it serves.
pub const RECOVERY: &str = "recovery";
/// A try that recovers a sandbox or asks its guest.
pub const SETTLING: &str = "settling check";
/// The keepers of the remote process's backings.
pub const KEEPERS: &str = "backing keeper";

/// What must move, and when it last did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// What moves.
    pub name: &'static str,
    /// What it is at.
    pub subject: String,
    /// When it moved last.
    pub moved: Instant,
}

/// A mark that has not moved for longer than the process's bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stall {
    /// What does not move.
    pub name: &'static str,
    /// What it is at.
    pub subject: String,
    /// How long it has not moved.
    pub stands: Duration,
}

impl std::fmt::Display for Stall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} has not moved for {} s: {}",
            self.name,
            self.stands.as_secs(),
            self.subject
        )
    }
}

/// The marks of one process.
#[derive(Debug, Default)]
pub struct Progress {
    marks: Mutex<AHashMap<&'static str, (String, Instant)>>,
}

impl Progress {
    /// No mark.
    pub fn new() -> Self {
        Progress::default()
    }

    /// The mark `name` moves to `subject`.
    pub fn moved(&self, name: &'static str, subject: impl Into<String>) {
        self.moved_at(name, subject, Instant::now());
    }

    /// [`Progress::moved`] at `now`.
    pub fn moved_at(&self, name: &'static str, subject: impl Into<String>, now: Instant) {
        self.marks.lock().insert(name, (subject.into(), now));
    }

    /// The mark `name` is at its end: nothing of it has to move any more.
    pub fn ended(&self, name: &'static str) {
        self.marks.lock().remove(name);
    }

    /// What the mark `name` is at.
    pub fn at(&self, name: &'static str) -> Option<String> {
        self.marks
            .lock()
            .get(name)
            .map(|(subject, _)| subject.clone())
    }

    /// The mark that has stood longest.
    pub fn oldest(&self) -> Option<Mark> {
        self.marks
            .lock()
            .iter()
            .min_by_key(|(_, (_, moved))| *moved)
            .map(|(name, (subject, moved))| Mark {
                name,
                subject: subject.clone(),
                moved: *moved,
            })
    }
}

/// The stall of `mark` at `now`, where it has stood for `bound` or longer.
pub(crate) fn stall_of(mark: Mark, bound: Duration, now: Instant) -> Option<Stall> {
    let stands = now.saturating_duration_since(mark.moved);
    (stands >= bound).then_some(Stall {
        name: mark.name,
        subject: mark.subject,
        stands,
    })
}

#[cfg(test)]
#[path = "progress.test.rs"]
mod tests;
