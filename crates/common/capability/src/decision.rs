//! The decision of one capability from its setting and what its probe found.

use std::fmt;
use std::str::FromStr;

use agentrun_metrics::LabelSet;
use serde::{Serialize, Serializer};
use snafu::ensure;

use crate::capability::{CapabilityKind, HostCapability, Process};
use crate::error::{Error, InvalidSettingSnafu, NotUsedBySnafu, RefusedOnSnafu, RefusedSnafu};

/// The setting of an optional capability.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Setting {
    /// Take the feature where the probe finds it.
    Auto,
    /// Refuse a host without the feature.
    On,
    /// Take the second path and do not probe.
    Off,
}

impl Setting {
    /// The setting's spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Setting::Auto => "auto",
            Setting::On => "on",
            Setting::Off => "off",
        }
    }
}

impl FromStr for Setting {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Error> {
        match text {
            "auto" => Ok(Setting::Auto),
            "on" => Ok(Setting::On),
            "off" => Ok(Setting::Off),
            _ => InvalidSettingSnafu { value: text }.fail(),
        }
    }
}

impl fmt::Display for Setting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for Setting {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// How a decision was chosen: the `choice` label of `agentrun_capability_enabled`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "choice")]
pub enum Choice {
    /// A required capability: one code path.
    Required,
    /// An optional capability set `auto`.
    Auto,
    /// An optional capability set `on`.
    On,
    /// An optional capability set `off`.
    Off,
    /// A capability the process adapts to with no setting.
    Automatic,
}

impl Choice {
    /// The choice's name.
    pub fn as_str(self) -> &'static str {
        Self::value(self.index(), 0)
    }

    const fn of(setting: Setting) -> Self {
        match setting {
            Setting::Auto => Choice::Auto,
            Setting::On => Choice::On,
            Setting::Off => Choice::Off,
        }
    }
}

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for Choice {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// What a probe found: whether the feature is present, and what was seen, for the log line, the
/// doctor and a refusal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProbeOutcome {
    /// Whether the feature is present.
    pub present: bool,
    /// What the probe saw.
    pub found: String,
}

impl ProbeOutcome {
    /// The feature is present.
    pub fn present(found: impl Into<String>) -> Self {
        Self {
            present: true,
            found: found.into(),
        }
    }

    /// The feature is absent.
    pub fn absent(found: impl Into<String>) -> Self {
        Self {
            present: false,
            found: found.into(),
        }
    }

    /// The answer of every probe off Linux.
    pub fn not_linux() -> Self {
        Self::absent("not Linux")
    }

    /// This outcome and then `next`: present only when both are, found as both say.
    pub fn and(self, next: ProbeOutcome) -> Self {
        if !self.present {
            return self;
        }
        Self {
            present: next.present,
            found: format!("{}; {}", self.found, next.found),
        }
    }
}

impl fmt::Display for ProbeOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = if self.present { "present" } else { "absent" };
        write!(f, "{state}: {}", self.found)
    }
}

/// The decision of one capability for one process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityDecision {
    /// The capability.
    pub capability: HostCapability,
    /// The process that decided it.
    pub process: Process,
    /// How it was chosen.
    pub choice: Choice,
    /// Whether the process takes the feature's path.
    pub enabled: bool,
    /// What the probe found; `None` when a setting of `off` kept it from probing.
    pub probe: Option<ProbeOutcome>,
}

impl CapabilityDecision {
    /// The decision's log text: `enabled` or `disabled`, and what the probe found.
    pub fn summary(&self) -> String {
        let state = if self.enabled { "enabled" } else { "disabled" };
        match &self.probe {
            Some(probe) => format!("{state} ({probe})"),
            None => format!("{state} (not probed)"),
        }
    }
}

/// Decides `capability` for `process`: required, it must be present; optional, `setting` (else
/// its default) chooses, and `off` does not probe; automatic, it is taken where present.
/// `setting` is read only for an optional capability. `probe` runs at most once.
///
/// A required capability the probe does not find, and an optional one set `on` that it does
/// not find, refuse the process's start.
pub fn decide(
    capability: HostCapability,
    process: Process,
    setting: Option<Setting>,
    probe: impl FnOnce() -> ProbeOutcome,
) -> Result<CapabilityDecision, Error> {
    let spec = capability.spec();
    ensure!(
        spec.processes.contains(&process),
        NotUsedBySnafu {
            capability,
            process
        }
    );
    let decision = |choice, enabled, probe| CapabilityDecision {
        capability,
        process,
        choice,
        enabled,
        probe,
    };
    match spec.kind {
        CapabilityKind::Required => {
            let found = probe();
            ensure!(
                found.present,
                RefusedSnafu {
                    capability,
                    process,
                    found: found.found,
                }
            );
            Ok(decision(Choice::Required, true, Some(found)))
        }
        CapabilityKind::Automatic => {
            let found = probe();
            Ok(decision(Choice::Automatic, found.present, Some(found)))
        }
        CapabilityKind::Optional {
            setting: key,
            default,
        } => {
            let setting = setting.unwrap_or(default);
            let choice = Choice::of(setting);
            match setting {
                Setting::Off => Ok(decision(choice, false, None)),
                Setting::Auto => {
                    let found = probe();
                    Ok(decision(choice, found.present, Some(found)))
                }
                Setting::On => {
                    let found = probe();
                    ensure!(
                        found.present,
                        RefusedOnSnafu {
                            capability,
                            process,
                            setting: key.unwrap_or(capability.as_str()),
                            found: found.found,
                        }
                    );
                    Ok(decision(choice, true, Some(found)))
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "decision.test.rs"]
mod tests;
