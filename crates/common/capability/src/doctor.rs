//! The doctor's report: every probe run, one line per feature with its choice.

use serde::Serialize;
use snafu::ResultExt;

use crate::capability::{CapabilityKind, HostCapability, Process};
use crate::decision::{Choice, Setting, decide};
use crate::error::{Error, ReportSnafu};
use crate::probe::Prober;

/// One feature of the doctor's report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DoctorRow {
    /// The capability.
    pub capability: HostCapability,
    /// The processes that use it.
    pub processes: &'static [Process],
    /// `required`, `optional` or `automatic`.
    pub kind: &'static str,
    /// When a required capability applies, where not always.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<&'static str>,
    /// The setting of an optional capability.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setting: Option<Setting>,
    /// How it is chosen.
    pub choice: Choice,
    /// Whether the probe found it. The doctor probes every feature, `off` ones too.
    pub present: bool,
    /// What the probe saw.
    pub found: String,
    /// Whether the process would take the feature's path.
    pub enabled: bool,
    /// Whether the host is refused for it.
    pub refused: bool,
    /// What the process does without it.
    pub without: &'static str,
}

impl DoctorRow {
    /// The row's state: `enabled`, `disabled` or `refused`.
    pub fn state(&self) -> &'static str {
        if self.refused {
            "refused"
        } else if self.enabled {
            "enabled"
        } else {
            "disabled"
        }
    }

    /// The row's line: the capability, its kind, its choice, its state and what was found.
    pub fn line(&self) -> String {
        format!(
            "{:<27} {:<9} {:<9} {:<8} {}",
            self.capability.as_str(),
            self.kind,
            self.choice.as_str(),
            self.state(),
            self.found
        )
    }
}

/// The report of `agentrund --doctor`: every probe run once, one row per feature with its
/// choice, and the warnings no check judges.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DoctorReport {
    /// Whether no feature refuses the host.
    pub passed: bool,
    /// One row per feature, in order.
    pub capabilities: Vec<DoctorRow>,
    /// What the operator should know that refuses nothing.
    pub warnings: Vec<String>,
}

impl DoctorReport {
    /// Probes and decides each capability of `wanted` with its setting (`None` for the default).
    pub fn run(prober: &dyn Prober, wanted: &[(HostCapability, Option<Setting>)]) -> Self {
        let capabilities: Vec<DoctorRow> = wanted
            .iter()
            .map(|&(capability, setting)| row(prober, capability, setting))
            .collect();
        Self {
            passed: capabilities.iter().all(|row| !row.refused),
            capabilities,
            warnings: prober.warnings(),
        }
    }

    /// Probes and decides every capability, each with the setting `setting_of` names.
    pub fn run_all(
        prober: &dyn Prober,
        setting_of: impl Fn(HostCapability) -> Option<Setting>,
    ) -> Self {
        let wanted: Vec<_> = HostCapability::ALL
            .iter()
            .map(|&capability| (capability, setting_of(capability)))
            .collect();
        Self::run(prober, &wanted)
    }

    /// Whether no feature refuses the host.
    pub fn passed(&self) -> bool {
        self.passed
    }

    /// The rows that refuse the host.
    pub fn refusals(&self) -> impl Iterator<Item = &DoctorRow> {
        self.capabilities.iter().filter(|row| row.refused)
    }

    /// The row of `capability`, if the report has one.
    pub fn row(&self, capability: HostCapability) -> Option<&DoctorRow> {
        self.capabilities
            .iter()
            .find(|row| row.capability == capability)
    }

    /// One line per feature with its choice, then one per warning.
    pub fn lines(&self) -> Vec<String> {
        self.capabilities
            .iter()
            .map(DoctorRow::line)
            .chain(
                self.warnings
                    .iter()
                    .map(|warning| format!("warning: {warning}")),
            )
            .collect()
    }

    /// The report as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        serde_json::to_string_pretty(self).context(ReportSnafu)
    }
}

fn row(prober: &dyn Prober, capability: HostCapability, setting: Option<Setting>) -> DoctorRow {
    let spec = capability.spec();
    let probe = prober.probe(capability);
    let process = spec.processes.first().copied().unwrap_or(Process::Control);
    let setting = match spec.kind {
        CapabilityKind::Optional { default, .. } => Some(setting.unwrap_or(default)),
        CapabilityKind::Required | CapabilityKind::Automatic => None,
    };
    let (choice, enabled, refused) = match decide(capability, process, setting, || probe.clone()) {
        Ok(decision) => (decision.choice, decision.enabled, false),
        Err(_) => (
            match setting {
                Some(Setting::On) => Choice::On,
                Some(Setting::Auto) => Choice::Auto,
                Some(Setting::Off) => Choice::Off,
                None => Choice::Required,
            },
            false,
            true,
        ),
    };
    DoctorRow {
        capability,
        processes: spec.processes,
        kind: spec.kind.as_str(),
        condition: spec.condition,
        setting,
        choice,
        present: probe.present,
        found: probe.found,
        enabled,
        refused,
        without: spec.without,
    }
}

#[cfg(test)]
#[path = "doctor.test.rs"]
mod tests;
