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
    /// Whether the proof that decides it did not run: nothing is known of it.
    pub unproven: bool,
    /// What the process does without it.
    pub without: &'static str,
}

impl DoctorRow {
    /// The row's state: `enabled`, `disabled`, `refused` or `unproven`.
    pub fn state(&self) -> &'static str {
        if self.refused {
            "refused"
        } else if self.unproven {
            "unproven"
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
/// choice, the warnings no check judges, and what else refuses the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DoctorReport {
    /// Whether nothing refuses the host.
    pub passed: bool,
    /// One row per feature, in order.
    pub capabilities: Vec<DoctorRow>,
    /// What the operator should know that refuses nothing.
    pub warnings: Vec<String>,
    /// What refuses the host beside its features.
    pub refusals: Vec<String>,
    /// What the node's guests need beside those features, where they boot firmware.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub guests: Vec<GuestLine>,
    /// What the host says of itself that nothing here judges.
    pub host: HostLines,
}

/// How one thing that the node's guests need was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GuestState {
    /// As they need it.
    Passed,
    /// The guests run, at a cost the line names.
    Warned,
    /// The node does not start.
    Refused,
    /// Nothing these guests use.
    NotApplicable,
}

impl GuestState {
    /// The state's name.
    pub const fn as_str(self) -> &'static str {
        match self {
            GuestState::Passed => "passed",
            GuestState::Warned => "warned",
            GuestState::Refused => "refused",
            GuestState::NotApplicable => "not applicable",
        }
    }
}

/// One thing that the node's guests need, as the doctor found it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GuestLine {
    /// What they need.
    pub what: &'static str,
    /// How it was found.
    pub state: GuestState,
    /// What was found.
    pub found: String,
}

impl GuestLine {
    /// The line's text, in the columns of [`DoctorRow::line`].
    pub fn line(&self) -> String {
        format!(
            "{:<27} {:<19} {}",
            format!("guests: {}", self.what),
            self.state.as_str(),
            self.found
        )
    }
}

/// What a host says of itself that no check judges.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct HostLines {
    /// The kernel's release.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kernel: Option<String>,
    /// The kernel's line on Meltdown ([`meltdown_line`](crate::meltdown_line)).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meltdown: Option<String>,
    /// The class of KVM whose saved states the host reads, `linux-<major>.<minor>` with `-pvm`
    /// on a PVM host: a node here is of that kind. None where nothing serves `/dev/kvm`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kvm_abi: Option<String>,
}

impl DoctorReport {
    /// Probes and decides each capability of `wanted`, what a start decides, with its setting
    /// (`None` for the default), and looks at each of `beside`, which refuses no host: no start
    /// asks for it.
    pub fn run(
        prober: &dyn Prober,
        wanted: &[(HostCapability, Option<Setting>)],
        beside: &[HostCapability],
    ) -> Self {
        let mut capabilities: Vec<DoctorRow> = wanted
            .iter()
            .map(|&(capability, setting)| row(prober, capability, setting))
            .collect();
        capabilities.extend(beside.iter().map(|&capability| DoctorRow {
            refused: false,
            ..row(prober, capability, None)
        }));
        let place = |row: &DoctorRow| {
            HostCapability::ALL
                .iter()
                .position(|c| *c == row.capability)
        };
        capabilities.sort_by_key(place);
        Self {
            passed: capabilities.iter().all(|row| !row.refused),
            capabilities,
            warnings: prober.warnings(),
            refusals: Vec::new(),
            guests: Vec::new(),
            host: prober.host_lines(),
        }
    }

    /// Adds what the node's guests need; a line that refuses the node refuses the host.
    pub fn add_guests(&mut self, lines: Vec<GuestLine>) {
        self.passed &= lines.iter().all(|line| line.state != GuestState::Refused);
        self.guests.extend(lines);
    }

    /// Refuses the host for `why`, beside its features.
    pub fn refuse(&mut self, why: Option<String>) {
        self.passed &= why.is_none();
        self.refusals.extend(why);
    }

    /// Whether nothing refuses the host.
    pub fn passed(&self) -> bool {
        self.passed
    }

    /// The rows that refuse the host.
    pub fn refused_rows(&self) -> impl Iterator<Item = &DoctorRow> {
        self.capabilities.iter().filter(|row| row.refused)
    }

    /// The row of `capability`, if the report has one.
    pub fn row(&self, capability: HostCapability) -> Option<&DoctorRow> {
        self.capabilities
            .iter()
            .find(|row| row.capability == capability)
    }

    /// One line per feature with its choice, then one for each thing the node's guests need, one
    /// per warning, and one for all else that refuses the host.
    pub fn lines(&self) -> Vec<String> {
        self.capabilities
            .iter()
            .map(DoctorRow::line)
            .chain(self.guests.iter().map(GuestLine::line))
            .chain(
                self.warnings
                    .iter()
                    .map(|warning| format!("warning: {warning}")),
            )
            .chain(self.refusals.iter().map(|why| format!("refused: {why}")))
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
    let unproven = !probe.present && prober.awaits_proof(capability);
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
        refused: refused && !unproven,
        unproven,
        without: spec.without,
    }
}

#[cfg(test)]
#[path = "doctor.test.rs"]
mod tests;
