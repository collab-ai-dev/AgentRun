//! `agentrun_capability_enabled{process, capability, choice}`: each decision, exported as decided.

use std::fmt;
use std::sync::{PoisonError, RwLock};

use agentrun_metrics::{Descriptor, LabelSet, MetricFamily, MetricKind, Sample};
use snafu::ensure;

use crate::capability::{HostCapability, Process};
use crate::decision::{CapabilityDecision, Choice};
use crate::error::{AlreadyDecidedSnafu, Error};

/// The label names of the family.
const LABELS: &[&str] = &["process", "capability", "choice"];

/// The family every process that decides capabilities registers.
pub static CAPABILITY_ENABLED: CapabilityFamily = CapabilityFamily::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    process: Process,
    capability: HostCapability,
    choice: Choice,
    enabled: bool,
}

/// `agentrun_capability_enabled{process, capability, choice}`: one series per decision, 1 where
/// the process takes the feature's path and 0 where it does not. Only decided capabilities are
/// series, so a process exports what it decided and nothing of what it never uses.
///
/// A decision is recorded once: recording one capability twice for one process is refused, and
/// rows are never removed, so a series keeps its place for the process's life.
pub struct CapabilityFamily {
    descriptor: Descriptor,
    rows: RwLock<Vec<Row>>,
}

impl CapabilityFamily {
    /// An empty family.
    pub const fn new() -> Self {
        Self {
            descriptor: Descriptor::new(
                "agentrun_capability_enabled",
                "Whether a process takes a host capability's path (1) or its second path (0), by how the capability was chosen",
            ),
            rows: RwLock::new(Vec::new()),
        }
    }

    /// Records `decision`. Refused when its process already recorded its capability.
    pub fn record(&self, decision: &CapabilityDecision) -> Result<(), Error> {
        let mut rows = self.rows.write().unwrap_or_else(PoisonError::into_inner);
        ensure!(
            !rows.iter().any(|row| row.process == decision.process
                && row.capability == decision.capability),
            AlreadyDecidedSnafu {
                capability: decision.capability,
                process: decision.process,
            }
        );
        rows.push(Row {
            process: decision.process,
            capability: decision.capability,
            choice: decision.choice,
            enabled: decision.enabled,
        });
        Ok(())
    }

    /// Whether `process` takes the path of `capability`, if it decided it.
    pub fn enabled(&self, process: Process, capability: HostCapability) -> Option<bool> {
        self.rows
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|row| row.process == process && row.capability == capability)
            .map(|row| row.enabled)
    }

    /// The decisions recorded.
    pub fn len(&self) -> usize {
        self.rows
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Whether nothing is recorded.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn row(&self, series: usize) -> Option<Row> {
        self.rows
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(series)
            .copied()
    }
}

impl Default for CapabilityFamily {
    fn default() -> Self {
        Self::new()
    }
}

impl MetricFamily for CapabilityFamily {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn kind(&self) -> MetricKind {
        MetricKind::Gauge
    }

    fn label_names(&self) -> &'static [&'static str] {
        LABELS
    }

    fn label_value(&self, series: usize, label: usize) -> &'static str {
        let Some(row) = self.row(series) else {
            return "";
        };
        match label {
            0 => row.process.as_str(),
            1 => row.capability.as_str(),
            2 => row.choice.as_str(),
            _ => "",
        }
    }

    fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>)) {
        // A copy, so the encoder's label reads never wait on this lock while it is held.
        let rows = self
            .rows
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        for (series, row) in rows.iter().enumerate() {
            visitor(series, Sample::Gauge(i64::from(row.enabled)));
        }
    }
}

impl fmt::Debug for CapabilityFamily {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CapabilityFamily")
            .field("name", &self.descriptor.name())
            .field("decisions", &self.len())
            .finish()
    }
}

/// Checks that the label sets the family names are the derived ones.
const _: () = {
    assert!(Process::NAMES.len() == 1);
    assert!(HostCapability::NAMES.len() == 1);
    assert!(Choice::NAMES.len() == 1);
};

#[cfg(test)]
#[path = "family.test.rs"]
mod tests;
