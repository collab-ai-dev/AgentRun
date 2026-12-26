//! The state mapping: how each native state shows to the E2B SDK.

use agentrun_api::models::{Sandbox, SandboxState as NativeState};

use crate::wire::models::SandboxState;

/// Where a native state shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// Listed and read with this E2B state.
    Listed(SandboxState),
    /// Read with this E2B state but never listed: a start that has not finished.
    ReadOnly(SandboxState),
    /// Never listed; a read answers `404`.
    Hidden,
}

impl Shown {
    /// The E2B state of a native state. The match names every native state, so a state added later fails
    /// the build here until it has a row.
    pub const fn of(state: NativeState) -> Shown {
        match state {
            NativeState::Running
            | NativeState::Snapshotting
            | NativeState::Forking
            | NativeState::RollingBack
            | NativeState::Resuming => Shown::Listed(SandboxState::Running),
            NativeState::Creating | NativeState::Restoring => {
                Shown::ReadOnly(SandboxState::Running)
            }
            // An archived sandbox is `paused` natively.
            NativeState::Pausing | NativeState::Paused | NativeState::Archiving => {
                Shown::Listed(SandboxState::Paused)
            }
            NativeState::Killing | NativeState::Quarantined => Shown::Hidden,
        }
    }

    /// The E2B state of a sandbox. One whose bytes are still the archive's is paused, its restore
    /// pending or not: a connect resumes it, or joins its restore.
    pub fn of_record(record: &Sandbox) -> Shown {
        if record.archived && record.state == NativeState::Restoring {
            return Shown::Listed(SandboxState::Paused);
        }
        Shown::of(record.state)
    }

    /// The E2B state a single read answers, or `None` where a read answers `404`.
    pub const fn read(self) -> Option<SandboxState> {
        match self {
            Shown::Listed(state) | Shown::ReadOnly(state) => Some(state),
            Shown::Hidden => None,
        }
    }

    /// The E2B state a list answers, or `None` where the sandbox is not listed.
    pub const fn listed(self) -> Option<SandboxState> {
        match self {
            Shown::Listed(state) => Some(state),
            Shown::ReadOnly(_) | Shown::Hidden => None,
        }
    }
}

/// Every native state in the order of the native enumeration.
const NATIVE_STATES: [NativeState; 12] = [
    NativeState::Creating,
    NativeState::Restoring,
    NativeState::Running,
    NativeState::Snapshotting,
    NativeState::Forking,
    NativeState::Pausing,
    NativeState::Paused,
    NativeState::Archiving,
    NativeState::Resuming,
    NativeState::RollingBack,
    NativeState::Killing,
    NativeState::Quarantined,
];

/// The native states a list asks for the E2B states `wanted`: every native state listed as one of them, or
/// as any E2B state where `wanted` is empty.
pub fn native_states(wanted: &[SandboxState]) -> Vec<NativeState> {
    NATIVE_STATES
        .into_iter()
        .filter(|native| {
            Shown::of(*native)
                .listed()
                .is_some_and(|state| wanted.is_empty() || wanted.contains(&state))
        })
        .collect()
}

#[cfg(test)]
#[path = "state.test.rs"]
mod tests;
