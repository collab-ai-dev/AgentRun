//! The hold of the workload before a capture that keeps its live mounts.
//!
//! A page that a process stored through a shared mapping of a live mount's file reaches the
//! mount's server when the guest's kernel writes it back. After a restore another server answers,
//! which knows no handle of the first one, so what was not written back by then never is. The hold
//! stops every process of the workload, then writes the mounts back: from its answer on they have
//! no page left to write, and no process that makes one.
//!
//! - **The order.** The agent runs in the workload's cgroup, where its children are born, and the
//!   freeze of that cgroup would stop it as well. So the births stop first, then the agent leaves
//!   the cgroup, then the cgroup freezes. The end of the hold goes back the other way: the thaw,
//!   then the agent's return, then the births. A child born in between would be neither frozen nor
//!   held to the workload's memory.
//! - **A write-back that waits for a server that is gone** cannot be cancelled: each runs on a
//!   thread of its own, and the answer goes out at the deadline all the same.
//! - **The hold's end** is `release_workload`, or the seed of the next restore. An end that fails
//!   stays owed, and the next one tries it again.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use agentrun_guest_wire::operations::{
    HoldWorkloadRequest, HoldWorkloadResponse, ReleaseWorkloadResponse,
};
use agentrun_guest_wire::{AgentError, AgentErrorCode};
use parking_lot::Mutex;

use crate::spawn::Births;

/// How often a cgroup that freezes is asked whether every process stopped.
const ASK_EVERY: Duration = Duration::from_millis(1);

/// The system calls of a hold.
pub trait HoldSystem: Send + Sync + 'static {
    /// Moves the agent, every thread of it, out of the workload's cgroup.
    fn leave(&self) -> io::Result<()>;

    /// Moves the agent, every thread of it, back into the workload's cgroup.
    fn enter(&self) -> io::Result<()>;

    /// Freezes the workload's cgroup, or thaws it.
    fn set_frozen(&self, frozen: bool) -> io::Result<()>;

    /// Whether every process of the workload's cgroup stopped.
    fn is_frozen(&self) -> io::Result<bool>;

    /// Writes back the filesystem mounted at `path`; a page its server refused is an error.
    fn write_back(&self, path: &str) -> io::Result<()>;
}

/// The workload's hold.
pub struct WorkloadHold {
    system: Arc<dyn HoldSystem>,
    births: Births,
    /// Whether a hold stands, or the end of one is owed.
    held: Mutex<bool>,
}

impl std::fmt::Debug for WorkloadHold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkloadHold")
            .field("held", &*self.held.lock())
            .finish_non_exhaustive()
    }
}

/// A refusal that says `reason`, a word the host may match, and what came with it.
fn refused(reason: &str, why: impl std::fmt::Display, retryable: bool) -> AgentError {
    AgentError {
        code: if retryable {
            AgentErrorCode::Conflict
        } else {
            AgentErrorCode::Internal
        },
        message: format!("{reason}: {why}"),
        retryable,
    }
}

impl WorkloadHold {
    /// A hold over `system` of the processes born through `births`.
    pub fn new(system: Arc<dyn HoldSystem>, births: Births) -> WorkloadHold {
        WorkloadHold {
            system,
            births,
            held: Mutex::new(false),
        }
    }

    /// Whether a hold stands.
    pub fn is_held(&self) -> bool {
        *self.held.lock()
    }

    /// Stops the workload and writes back what it stored at the request's paths. An error leaves
    /// the workload running. Blocks, at most for the request's budget.
    pub fn hold(&self, request: &HoldWorkloadRequest) -> Result<HoldWorkloadResponse, AgentError> {
        let started = Instant::now();
        let deadline = started + Duration::from_millis(u64::from(request.budget_ms.max(1)));
        let mut held = self.held.lock();
        if !*held {
            if !self.births.pause(deadline) {
                return Err(refused("births_busy", "a process start did not end", true));
            }
            *held = true;
        }
        let written = self
            .stop(deadline)
            .and_then(|()| self.write_back(&request.sync_paths, deadline));
        if let Err(error) = written {
            self.end(&mut held)?;
            return Err(error);
        }
        Ok(HoldWorkloadResponse {
            synced: request.sync_paths.clone(),
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        })
    }

    /// Ends the hold that stands: the workload runs on.
    pub fn release(&self) -> Result<ReleaseWorkloadResponse, AgentError> {
        let mut held = self.held.lock();
        let released = *held;
        if released {
            self.end(&mut held)?;
        }
        Ok(ReleaseWorkloadResponse { released })
    }

    fn stop(&self, deadline: Instant) -> Result<(), AgentError> {
        let cgroup = |error: io::Error| refused("cgroup", error, false);
        self.system.leave().map_err(cgroup)?;
        self.system.set_frozen(true).map_err(cgroup)?;
        while !self.system.is_frozen().map_err(cgroup)? {
            if Instant::now() >= deadline {
                return Err(refused("not_frozen", "a process did not stop", true));
            }
            std::thread::sleep(ASK_EVERY);
        }
        Ok(())
    }

    fn write_back(&self, paths: &[String], deadline: Instant) -> Result<(), AgentError> {
        let (done, ended) = std::sync::mpsc::channel();
        for path in paths {
            let (system, path, done) = (Arc::clone(&self.system), path.clone(), done.clone());
            std::thread::Builder::new()
                .name("agentrun-write-back".to_owned())
                .spawn(move || {
                    let written = system.write_back(&path);
                    let _ = done.send((path, written));
                })
                .map_err(|error| refused("sync_failed", error, false))?;
        }
        for _ in paths {
            let left = deadline.saturating_duration_since(Instant::now());
            match ended.recv_timeout(left) {
                Ok((_, Ok(()))) => {}
                Ok((path, Err(error))) => {
                    return Err(refused("sync_failed", format!("{path}: {error}"), false));
                }
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                    return Err(refused(
                        "sync_overran",
                        "a mount's server did not take its pages in time",
                        true,
                    ));
                }
            }
        }
        Ok(())
    }

    /// The thaw comes first: an agent that enters a frozen cgroup stops for good.
    fn end(&self, held: &mut bool) -> Result<(), AgentError> {
        self.system
            .set_frozen(false)
            .and_then(|()| self.system.enter())
            .map_err(|error| {
                crate::log::line(&format!("the workload's hold did not end: {error}"));
                refused("cgroup", format!("the hold did not end: {error}"), true)
            })?;
        self.births.resume();
        *held = false;
        Ok(())
    }
}

/// The guest's own cgroups and mounts.
#[derive(Debug)]
pub struct KernelHold {
    root: std::path::PathBuf,
    places: crate::within::Places,
}

impl KernelHold {
    /// The hierarchy of the guest, with the workload's paths where `places` has them.
    pub fn of_guest(places: crate::within::Places) -> KernelHold {
        KernelHold {
            root: crate::cgroup::ROOT.into(),
            places,
        }
    }

    fn workload(&self, file: &str) -> std::path::PathBuf {
        self.root.join(crate::cgroup::WORKLOAD_NAME).join(file)
    }
}

impl HoldSystem for KernelHold {
    fn leave(&self) -> io::Result<()> {
        // `0` is the process that writes it.
        std::fs::write(self.root.join("cgroup.procs"), "0")
    }

    fn enter(&self) -> io::Result<()> {
        std::fs::write(self.workload("cgroup.procs"), "0")
    }

    fn set_frozen(&self, frozen: bool) -> io::Result<()> {
        std::fs::write(
            self.workload("cgroup.freeze"),
            if frozen { "1" } else { "0" },
        )
    }

    fn is_frozen(&self) -> io::Result<bool> {
        let events = std::fs::read_to_string(self.workload("cgroup.events"))?;
        Ok(events.lines().any(|line| line == "frozen 1"))
    }

    #[cfg(target_os = "linux")]
    fn write_back(&self, path: &str) -> io::Result<()> {
        let mount = std::fs::File::open(self.places.at(path))?;
        rustix::fs::syncfs(&mount).map_err(Into::into)
    }

    /// Only Linux has the call, and only a Linux guest runs this agent.
    #[cfg(not(target_os = "linux"))]
    fn write_back(&self, path: &str) -> io::Result<()> {
        std::fs::File::open(self.places.at(path)).map(drop)
    }
}

#[cfg(test)]
#[path = "hold.test.rs"]
mod tests;
