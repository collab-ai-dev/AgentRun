//! What a checkpoint of a guest's memory says of the SDK daemon in it.
//!
//! The memory holds the daemon as a running program, with its credential, its variables and its
//! metadata document. A start from it leaves out what the memory already has, and this record,
//! written at the capture under the sandbox's lock, says whether it has it: a replacement starts
//! a daemon before it initializes it, so a capture may find one that nobody told anything.

use agentrun_node_store::SandboxRecord;
use serde::{Deserialize, Serialize};

use super::{EnvdPhase, EnvdRun};
use crate::engine::CheckpointRecord;

/// The SDK daemon of a captured guest, as its row knew it at the capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapturedEnvd {
    /// Where its run stood.
    pub phase: EnvdPhase,
    /// Its execution in the guest, once one ran. A row may name another one later: the guest's
    /// memory counts executions, and goes back with a rollback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<u64>,
    /// Whether the guest held variables that the daemon had not taken.
    pub variables_owed: bool,
}

impl CapturedEnvd {
    /// The daemon of a sandbox whose memory is captured now; none where its template runs none.
    pub(crate) fn of(record: &SandboxRecord) -> Option<Self> {
        let run = EnvdRun::of(record)?;
        Some(CapturedEnvd {
            phase: run.phase,
            execution: run.execution,
            variables_owed: crate::entry::environment::daemon_owed(record),
        })
    }

    /// The execution of a daemon that lacked nothing: it was ready, with every variable of its
    /// guest. A start from the memory may leave something out for this one only.
    pub fn complete(&self) -> Option<u64> {
        self.execution
            .filter(|_| self.phase == EnvdPhase::Ready && !self.variables_owed)
    }
}

/// The run of a sandbox restored from a memory of its own `tenancy`, where that memory holds its
/// daemon with this run's credential and lacks nothing: ready at the next epoch, with the
/// execution that the memory counts. None where the daemon has to be brought up again.
pub(crate) fn still_up(record: &SandboxRecord, checkpoint: &CheckpointRecord) -> Option<EnvdRun> {
    let run = EnvdRun::of(record)?;
    let execution = checkpoint
        .envd
        .filter(|_| checkpoint.tenancy == record.tenancy.0)?
        .complete()?;
    Some(EnvdRun {
        phase: EnvdPhase::Ready,
        epoch: run.epoch.saturating_add(1),
        execution: Some(execution),
        ..run
    })
}

#[cfg(test)]
#[path = "captured.test.rs"]
mod tests;
