//! What the first hello of a run says of a guest that rests: how often it gives back what its
//! CPUs' free lists hold, and when it gives back what its kernel caches for the workload.
//!
//! - One function decides it for every start, so that no path says less than another.
//! - A hello is closed: an agent below the wire that knows the settings refuses it. So a start
//!   says them only to a guest whose description names a newer agent, and a start that asks what
//!   its guest cannot do is refused before its VMM starts.
//! - A restored guest's memory is the captured guest's, which may have been told anything: a
//!   restore says both, never included.
//! - Neither is a part of a template's identity, of a boot's fingerprint, of what restores a
//!   checkpoint or of a warm key: another interval of the node leaves every checkpoint and all
//!   stock as good as they were.

use agentrun_domain::IdleReclaimAsk;
use agentrun_guest_wire::GuestWireVersion;
use agentrun_guest_wire::operations::IdleReclaim;
use agentrun_vmm_ir::{GuestOs, VmSpec};

use crate::error::{EngineError, Result};

/// What a hello says of a guest that rests. A part that is absent leaves the guest as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuestSettings {
    /// How often the guest looks at its CPUs' free lists, in seconds; 0 is never.
    pub trim_free_lists_secs: Option<u32>,
    /// When the guest gives back its caches.
    pub idle_reclaim: Option<IdleReclaim>,
}

/// How a run starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RunStart {
    /// With a new kernel and a new agent, which know nothing.
    Boot,
    /// With the memory of the guest that was captured.
    Restore,
}

impl GuestSettings {
    /// What a start of the guest that `spec` describes says, on a node whose guests look at their
    /// free lists every `trim_free_lists_secs`; `asked` is what its sandbox asks.
    pub(crate) fn of_start(
        start: RunStart,
        spec: &VmSpec,
        trim_free_lists_secs: u32,
        asked: Option<IdleReclaimAsk>,
    ) -> Result<Self> {
        let system = spec.runtime.os;
        let rests = matches!(system, GuestOs::Linux | GuestOs::Android);
        let needs = GuestWireVersion::RESTING_SETTINGS;
        let agent = spec.tools.agent_wire;
        let knows = agent.major == needs.major && agent.minor >= needs.minor;
        if !(rests && knows) {
            if asked.is_none() {
                return Ok(GuestSettings::default());
            }
            let why = if rests {
                format!(
                    "the guest's agent speaks wire {}.{}, and {needs} is the first that does",
                    agent.major, agent.minor
                )
            } else {
                format!("a {} guest does not", system.as_str())
            };
            return Err(EngineError::Unsupported {
                what: format!("idle_reclaim: a guest that gives back its idle caches: {why}"),
                location: snafu::location!(),
            });
        }
        Ok(GuestSettings {
            trim_free_lists_secs: Some(trim_free_lists_secs),
            idle_reclaim: match (asked, start) {
                (Some(ask), _) => Some(told(ask)),
                (None, RunStart::Restore) => Some(IdleReclaim::OFF),
                (None, RunStart::Boot) => None,
            },
        })
    }

    /// What a take that asks says to stock that runs: its ask alone.
    pub(crate) fn of_take(ask: IdleReclaimAsk) -> Self {
        GuestSettings {
            trim_free_lists_secs: None,
            idle_reclaim: Some(told(ask)),
        }
    }
}

/// An ask as the wire says it.
fn told(ask: IdleReclaimAsk) -> IdleReclaim {
    IdleReclaim {
        after_secs: ask.after_secs(),
        min_growth_mib: ask.min_growth_mib(),
        max_cpu_millicores: ask.max_cpu_millicores(),
    }
}

#[cfg(test)]
#[path = "guest_settings.test.rs"]
mod tests;
