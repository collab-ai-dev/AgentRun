//! `SetOnlineVcpus`: brings the guest's online CPUs to a count, one CPU at a time. It onlines the
//! lowest offline CPU or offlines the highest online one, never CPU 0, and reads the online mask
//! again after each write. Each write runs on a thread of its own, at most [`WRITE_BOUND`].

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{SetOnlineVcpusRequest, SetOnlineVcpusResponse};

/// The CPUs' directory of a running guest.
pub const CPU_DIR: &str = "/sys/devices/system/cpu";
/// How long one write of a CPU's `online` may take.
pub const WRITE_BOUND: Duration = Duration::from_secs(10);
/// The most CPUs a request names.
pub const MOST: u32 = 32;

/// Parses a CPU list (`0-2,4`).
pub fn parse_list(text: &str) -> Result<BTreeSet<u32>, String> {
    let mut cpus = BTreeSet::new();
    for part in text.trim().split(',').filter(|part| !part.is_empty()) {
        let number = |word: &str| {
            word.trim()
                .parse::<u32>()
                .map_err(|_| format!("a CPU list names {word:?}"))
        };
        match part.split_once('-') {
            Some((first, last)) => {
                let (first, last) = (number(first)?, number(last)?);
                if first > last || last - first > 4096 {
                    return Err(format!("a CPU range {part:?}"));
                }
                cpus.extend(first..=last);
            }
            None => {
                cpus.insert(number(part)?);
            }
        }
    }
    Ok(cpus)
}

/// The guest's CPUs under `dir`.
#[derive(Debug)]
pub struct Cpus {
    dir: PathBuf,
    bound: Duration,
}

impl Cpus {
    /// The CPUs under `dir`, each write bounded by `bound`.
    pub fn new(dir: impl Into<PathBuf>, bound: Duration) -> Self {
        Cpus {
            dir: dir.into(),
            bound,
        }
    }

    fn mask(&self, name: &str) -> Result<BTreeSet<u32>, AgentError> {
        let path = self.dir.join(name);
        let text = std::fs::read_to_string(&path).map_err(|error| {
            agentrun_agent_core::internal(format!("cannot read {}: {error}", path.display()))
        })?;
        parse_list(&text).map_err(agentrun_agent_core::internal)
    }

    /// Writes `value` into CPU `cpu`'s `online` on a thread of its own, at most the bound.
    fn write(&self, cpu: u32, value: &'static str) -> Result<(), AgentError> {
        let path = self.dir.join(format!("cpu{cpu}")).join("online");
        let (done, result) = std::sync::mpsc::sync_channel(1);
        let target = path.clone();
        std::thread::Builder::new()
            .name("agentrun-cpu-online".to_owned())
            .spawn(move || {
                let _ = done.send(std::fs::write(&target, value));
            })
            .map_err(|error| {
                agentrun_agent_core::internal(format!("cannot start a CPU thread: {error}"))
            })?;
        match result.recv_timeout(self.bound) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(agentrun_agent_core::internal(format!(
                "cannot write {}: {error}",
                path.display()
            ))),
            Err(_) => Err(agentrun_agent_core::internal(format!(
                "a write of {} took longer than {} s",
                path.display(),
                self.bound.as_secs()
            ))),
        }
    }

    /// Brings the online CPUs to the request's count, within the CPUs the guest has.
    pub fn set_online(
        &self,
        request: &SetOnlineVcpusRequest,
    ) -> Result<SetOnlineVcpusResponse, AgentError> {
        if request.count == 0 || request.count > MOST {
            return Err(agentrun_agent_core::invalid(format!(
                "a count of {} CPUs is not 1 to {MOST}",
                request.count
            )));
        }
        let possible = self.mask("possible")?;
        let count = usize::try_from(request.count).unwrap_or(usize::MAX);
        if count > possible.len() {
            return Err(agentrun_agent_core::invalid(format!(
                "the guest has {} CPUs, fewer than {count}",
                possible.len()
            )));
        }
        // Each step changes one CPU; the steps are bounded by the CPUs the guest has.
        for _ in 0..=possible.len() {
            let online = self.mask("online")?;
            let next = if online.len() < count {
                possible
                    .iter()
                    .find(|cpu| **cpu != 0 && !online.contains(cpu))
                    .map(|cpu| (*cpu, "1"))
            } else if online.len() > count {
                online
                    .iter()
                    .rev()
                    .find(|cpu| **cpu != 0)
                    .map(|cpu| (*cpu, "0"))
            } else {
                None
            };
            let Some((cpu, value)) = next else {
                return Ok(SetOnlineVcpusResponse {
                    online: u32::try_from(online.len()).unwrap_or(u32::MAX),
                    possible: u32::try_from(possible.len()).unwrap_or(u32::MAX),
                });
            };
            self.write(cpu, value)?;
        }
        Err(agentrun_agent_core::internal(
            "the online CPUs did not reach their count",
        ))
    }
}

#[cfg(test)]
#[path = "cpus.test.rs"]
mod tests;
