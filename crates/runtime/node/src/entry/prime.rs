//! The commands that a template names for its startup build, and their runs.
//!
//! A readiness check says that the services of a guest answer. It does not say that they did their
//! first work: without these commands the first call of each sandbox starts an interpreter, reads
//! its libraries and fills its caches again.
//!
//! - **Twice.** A build runs them once its guest is ready, before anything settles, so the
//!   checkpoint holds what they leave: workers, caches, open files. Its recorder runs them again
//!   once the restored guest is ready, so the record holds what the same calls read after a
//!   restore. No other start runs them.
//! - **Keys.** A guest answers a key it has seen with its first answer, and the restored guest
//!   has seen the keys of the build: each command of each run has a key of its own.
//! - **As the application.** They run as the application does: its user, its directory and the
//!   sandbox's environment. What root left behind the application could not use.
//! - **Failures.** A command that does not exit with 0 within its time fails its run, and a run
//!   that fails ends the build: the checkpoint would hold a half of their work.

use std::time::Duration;

use agentrun_guest_wire::operations::ExecRequest;
use agentrun_identity::{OperationId, SandboxId};
use agentrun_vmm_driver::Driver;

use crate::engine::Engine;
use crate::entry::live_row;
use crate::error::{EngineError, Result};
use crate::restore::guest_failure;
use crate::subsystems::{CommandEnd, GuestError};

/// The commands that a start names for its startup build, as the guest's agent takes them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartupPrime {
    commands: Vec<(ExecRequest, Duration)>,
}

/// Which of a build's two runs of its commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrimeRun {
    /// In the build's guest, before its capture.
    Build,
    /// In the recorder, before its reads settle.
    Record,
}

impl PrimeRun {
    fn word(self) -> &'static str {
        match self {
            PrimeRun::Build => "build",
            PrimeRun::Record => "record",
        }
    }
}

impl StartupPrime {
    /// The commands that a template's start names; none for a start that names none.
    pub fn of(start: &serde_json::Value) -> Result<Option<StartupPrime>> {
        use serde_json::json;
        let Some(commands) = start.get("prime").and_then(serde_json::Value::as_array) else {
            return Ok(None);
        };
        let refused =
            |error: String| EngineError::invalid(format!("a start's prime commands: {error}"));
        let commands = commands
            .iter()
            .map(|command| {
                let timeout = command
                    .get("timeout_ms")
                    .and_then(serde_json::Value::as_u64)
                    .filter(|ms| *ms > 0)
                    .ok_or_else(|| refused("one names no timeout_ms".to_owned()))?;
                let mut exec = json!({ "argv": command.get("argv") });
                if let Some(cwd) = start.get("cwd").filter(|cwd| !cwd.is_null()) {
                    exec["cwd"] = cwd.clone();
                }
                exec["run_as"] = match start.get("user").and_then(serde_json::Value::as_str) {
                    None | Some("root") => json!({ "kind": "root" }),
                    Some(user) => json!({ "kind": "user", "name": user }),
                };
                let exec: ExecRequest =
                    serde_json::from_value(exec).map_err(|error| refused(error.to_string()))?;
                Ok((exec, Duration::from_millis(timeout)))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok((!commands.is_empty()).then_some(StartupPrime { commands }))
    }

    /// The most time that one run of the commands takes.
    pub fn bound(&self) -> Duration {
        self.commands.iter().map(|(_, timeout)| *timeout).sum()
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Runs the commands of `prime` in the ready guest of the build `operation`, before its
    /// capture. An error means that the guest holds a half of their work: it is not captured.
    pub fn prime_build(
        &self,
        sandbox: SandboxId,
        operation: OperationId,
        prime: &StartupPrime,
    ) -> Result<()> {
        self.run_prime(sandbox, operation, prime, PrimeRun::Build)
    }

    /// Runs the commands of `prime` in the ready guest of `sandbox`, in their order, for the
    /// `run` of the build `operation`. The first that does not exit with 0 within its time ends
    /// the run.
    pub(crate) fn run_prime(
        &self,
        sandbox: SandboxId,
        operation: OperationId,
        prime: &StartupPrime,
        run: PrimeRun,
    ) -> Result<()> {
        let core = &self.core;
        let entry = live_row(core, sandbox)?;
        let target = (core.live.filed(&sandbox))
            .and_then(|(backend, generation)| core.target(&entry, backend, generation))
            .ok_or_else(|| {
                EngineError::recovering(format!("sandbox {sandbox}: the node does not hold its VM"))
            })?;
        for (index, (exec, bound)) in prime.commands.iter().enumerate() {
            core.check_alive()?;
            let key = format!("{operation}:prime:{}:{index}", run.word());
            let ended = core.guest.run_exec(&target, &key, exec.clone(), *bound);
            let why = match ended {
                Ok(CommandEnd::Exited { exit_code: 0, .. }) => continue,
                Ok(CommandEnd::Exited { exit_code, stderr }) if stderr.is_empty() => {
                    format!("exited with {exit_code}")
                }
                Ok(CommandEnd::Exited { exit_code, stderr }) => {
                    format!("exited with {exit_code}: {stderr}")
                }
                Ok(CommandEnd::TimedOut) => {
                    format!("ran past its {} ms", bound.as_millis())
                }
                Ok(CommandEnd::Refused { reason }) | Err(GuestError::Unanswered { reason }) => {
                    format!("did not run: {reason}")
                }
                Ok(CommandEnd::Unseen { reason }) => format!("may run on: {reason}"),
                Err(error) => return Err(guest_failure(sandbox, error)),
            };
            return Err(EngineError::StartFailed {
                sandbox,
                reason: format!(
                    "command {index} of the template's prime, {:?}, {why}",
                    exec.argv
                ),
                output: None,
                location: snafu::location!(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "prime.test.rs"]
mod tests;
