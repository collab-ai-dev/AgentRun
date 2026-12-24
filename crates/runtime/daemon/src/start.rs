//! Each process's start order as data: every step in order, and whether this build composes it.
//! A process walks its order with [`Progress`], which logs each step and tells the service
//! manager the step it is at (`STATUS=`), so a start that hangs names where.

use agentrun_node_config::Choice;

use crate::error::{DaemonError, Result};
use crate::systemd::Manager;

/// How a process runs: as its unit (it follows stop signals and qualifies its host), or
/// embedded in a test (a token stops it, and the host is taken as it is).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunMode {
    /// Follow `SIGTERM`, `SIGINT` and the process's other signals.
    pub signals: bool,
    /// Probe the host and refuse one that does not qualify.
    pub qualify_host: bool,
}

impl RunMode {
    /// A process run by its unit.
    pub const UNIT: RunMode = RunMode {
        signals: true,
        qualify_host: true,
    };

    /// A process embedded in a test.
    pub const EMBEDDED: RunMode = RunMode {
        signals: false,
        qualify_host: false,
    };
}

/// One step of a start order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// What the step does.
    pub does: &'static str,
    /// Whether this build composes it; a step it does not is logged as skipped.
    pub composed: bool,
    /// Whether the step holds the process to less than its account may do. The log says at every
    /// start that such a step is not composed.
    pub restricts: bool,
}

/// The step in which a process gives up what it does not need.
pub const LANDLOCK: &str = "restrict the process with Landlock";

/// A step this build composes.
pub const fn step(does: &'static str) -> Step {
    Step {
        does,
        composed: true,
        restricts: false,
    }
}

/// A step of the design this build does not compose yet.
pub const fn not_composed(does: &'static str) -> Step {
    Step {
        does,
        composed: false,
        restricts: false,
    }
}

/// A step that would restrict the process and that this build does not compose yet.
pub const fn not_restricted(does: &'static str) -> Step {
    Step {
        does,
        composed: false,
        restricts: true,
    }
}

/// Refuses to start `process` where the node file asks that it run under a Landlock ruleset or
/// not at all: this build gives it none.
pub fn refuse_unrestricted(process: &str, landlock: Choice) -> Result<()> {
    match landlock {
        Choice::On => Err(DaemonError::refused(format!(
            "node.landlock is \"on\", and this build cannot restrict the {process} with Landlock: \
             set \"auto\" or \"off\" to run it without a ruleset"
        ))),
        Choice::Auto | Choice::Off => Ok(()),
    }
}

/// The index of the step that does `does` in `order`.
pub fn position(order: &[Step], does: &str) -> Option<usize> {
    order.iter().position(|step| step.does == does)
}

/// A walk through one process's start order.
#[derive(Debug)]
pub struct Progress<'a> {
    process: &'static str,
    order: &'static [Step],
    manager: &'a Manager,
    at: usize,
}

impl<'a> Progress<'a> {
    /// A walk of `process` through `order`.
    pub fn new(process: &'static str, order: &'static [Step], manager: &'a Manager) -> Self {
        Progress {
            process,
            order,
            manager,
            at: 0,
        }
    }

    /// Enters the step that does `does`, which follows the current one; the steps between are
    /// logged as passed (or not composed).
    pub fn enter(&mut self, does: &str) {
        let Some(index) = self.order[self.at..]
            .iter()
            .position(|step| step.does == does)
            .map(|offset| self.at + offset)
        else {
            tracing::warn!(process = self.process, step = does, "a step out of order");
            return;
        };
        for skipped in &self.order[self.at..index] {
            if skipped.restricts {
                tracing::warn!(
                    process = self.process,
                    step = skipped.does,
                    "this build does not restrict the process: its unit and its account are all \
                     that holds it"
                );
            } else if !skipped.composed {
                tracing::debug!(
                    process = self.process,
                    step = skipped.does,
                    "not composed by this build"
                );
            }
        }
        self.at = index;
        let total = self.order.len();
        tracing::info!(process = self.process, step = index + 1, total, "{does}");
        self.manager
            .status(&format!("{} {}/{total}: {does}", self.process, index + 1));
    }

    /// The step the walk is at.
    pub fn current(&self) -> &'static str {
        self.order.get(self.at).map_or("", |step| step.does)
    }
}

#[cfg(test)]
#[path = "start.test.rs"]
mod tests;
