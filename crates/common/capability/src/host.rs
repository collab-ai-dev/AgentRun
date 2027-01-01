//! A process's capabilities: decided once at its start, logged and exported alike.

use std::fmt;

use snafu::ensure;

use crate::capability::{HostCapability, Process};
use crate::decision::{CapabilityDecision, Setting, decide};
use crate::error::{AlreadyDecidedSnafu, Error};
use crate::family::CapabilityFamily;
use crate::probe::Prober;

/// The kernel's line on Meltdown, such as `Mitigation: PTI`: what a node states of its host and
/// what nothing judges. None where the kernel has no such line, or a blank one.
pub fn meltdown_line() -> Option<String> {
    let line = std::fs::read_to_string("/sys/devices/system/cpu/vulnerabilities/meltdown").ok()?;
    stated(&line)
}

/// A line of the kernel as a node states it.
fn stated(line: &str) -> Option<String> {
    let line = line.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

/// The capabilities one process decided at its start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostCapabilities {
    process: Process,
    decisions: Vec<CapabilityDecision>,
}

impl HostCapabilities {
    /// Decides each capability of `wanted` (with its setting, `None` for the default) once for
    /// `process`, probing with `prober`; logs one line per capability and records each decision
    /// in `family`.
    ///
    /// Every capability is decided and logged before an answer, so one start names every
    /// refusal; the answer is then the first refusal. A capability named twice, or one the
    /// process does not use, is refused before anything is probed.
    pub fn decide(
        process: Process,
        wanted: &[(HostCapability, Option<Setting>)],
        prober: &dyn Prober,
        family: &CapabilityFamily,
    ) -> Result<Self, Error> {
        for (index, (capability, _)) in wanted.iter().enumerate() {
            ensure!(
                !wanted[..index].iter().any(|(other, _)| other == capability),
                AlreadyDecidedSnafu {
                    capability: *capability,
                    process,
                }
            );
            ensure!(
                capability.spec().processes.contains(&process),
                crate::error::NotUsedBySnafu {
                    capability: *capability,
                    process,
                }
            );
        }
        let mut decisions = Vec::with_capacity(wanted.len());
        let mut first_refusal = None;
        for &(capability, setting) in wanted {
            match decide(capability, process, setting, || prober.probe(capability)) {
                Ok(decision) => {
                    log_decision(&decision);
                    family.record(&decision)?;
                    decisions.push(decision);
                }
                Err(refusal) => {
                    tracing::error!(
                        process = process.as_str(),
                        capability = capability.as_str(),
                        error = %refusal,
                        "capability refused"
                    );
                    first_refusal.get_or_insert(refusal);
                }
            }
        }
        match first_refusal {
            Some(refusal) => Err(refusal),
            None => Ok(Self { process, decisions }),
        }
    }

    /// Decides every capability `process` uses, each with the setting `setting_of` names.
    pub fn decide_all(
        process: Process,
        setting_of: impl Fn(HostCapability) -> Option<Setting>,
        prober: &dyn Prober,
        family: &CapabilityFamily,
    ) -> Result<Self, Error> {
        let wanted: Vec<_> = HostCapability::used_by(process)
            .map(|capability| (capability, setting_of(capability)))
            .collect();
        Self::decide(process, &wanted, prober, family)
    }

    /// The process that decided.
    pub fn process(&self) -> Process {
        self.process
    }

    /// Whether the process takes the path of `capability`; `false` where it did not decide it.
    pub fn is_enabled(&self, capability: HostCapability) -> bool {
        self.decision(capability)
            .is_some_and(|decision| decision.enabled)
    }

    /// The decision of `capability`, if the process decided it.
    pub fn decision(&self, capability: HostCapability) -> Option<&CapabilityDecision> {
        self.decisions
            .iter()
            .find(|decision| decision.capability == capability)
    }

    /// Every decision, in the order they were made.
    pub fn decisions(&self) -> &[CapabilityDecision] {
        &self.decisions
    }
}

fn log_decision(decision: &CapabilityDecision) {
    let found = decision
        .probe
        .as_ref()
        .map_or("not probed", |probe| probe.found.as_str());
    tracing::info!(
        process = decision.process.as_str(),
        capability = decision.capability.as_str(),
        choice = decision.choice.as_str(),
        enabled = decision.enabled,
        found,
        "capability decided"
    );
}

impl fmt::Display for HostCapabilities {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for decision in &self.decisions {
            writeln!(
                f,
                "{} {} {}: {}",
                self.process,
                decision.capability,
                decision.choice,
                decision.summary()
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "host.test.rs"]
mod tests;
