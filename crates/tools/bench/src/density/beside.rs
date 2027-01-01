//! What else tells whether a run's times are the node's: the programs of others that used the host
//! meanwhile, and how long the guests' vCPUs waited for a CPU.

use std::collections::BTreeMap;
use std::time::Instant;

use ahash::AHashMap;
use serde::Serialize;

use crate::density::sample::{Sources, procs, read, role_of, stat_ticks};
use crate::origin::sample::is_vcpu_thread;

/// The clock ticks of a second in `/proc`, on every Linux that this runs on.
const TICKS: f64 = 100.0;
/// The CPUs that compilers use together before they count: an editor's idle `cargo` is no load.
const BUSY_BUILD: f64 = 1.0;

/// What a program that takes a host's processors or memory from a run is, by its name; `None` for
/// one that is not looked for.
pub fn foreign_kind(program: &str) -> Option<&'static str> {
    match program {
        "agentrund" => Some("node"),
        "firecracker" | "cloud-hypervisor" | "qemu-system-x86_64" | "qemu-system-aarch64" => {
            Some("vmm")
        }
        "cargo" | "rustc" | "cc1" | "cc1plus" | "clang" | "ld" | "ld.lld" | "mold" => Some("build"),
        name if name.starts_with("agentrun-bench") => Some("bench"),
        _ => None,
    }
}

/// The programs of others on the host, from one reading to the next.
#[derive(Debug, Default)]
pub struct Others {
    /// The clock ticks of each compiler at the last reading, and when that was.
    builds: AHashMap<u32, u64>,
    at: Option<Instant>,
}

impl Others {
    /// The programs that run now, each with what it is: not this bench, nor the node that is
    /// measured, nor its VMMs. Compilers count once they used more than a CPU since the last
    /// reading.
    pub fn read(&mut self, sources: &Sources) -> Vec<(&'static str, String)> {
        let mut found = Vec::new();
        let mut compilers = Vec::new();
        let mut builds = AHashMap::new();
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return found;
        };
        let me = std::process::id();
        let group = (sources.cgroup.as_deref())
            .and_then(|cgroup| cgroup.strip_prefix("/sys/fs/cgroup").ok())
            .map(|group| format!("/{}/", group.display()));
        for entry in entries.flatten() {
            let Some(pid) = (entry.file_name().to_str()).and_then(|name| name.parse::<u32>().ok())
            else {
                continue;
            };
            let Ok(cmdline) = std::fs::read(entry.path().join("cmdline")) else {
                continue;
            };
            let argv: Vec<&str> = cmdline
                .split(|byte| *byte == 0)
                .filter_map(|word| std::str::from_utf8(word).ok())
                .filter(|word| !word.is_empty())
                .collect();
            let Some(program) = argv.first() else {
                continue;
            };
            let Some(what) = foreign_kind(program.rsplit('/').next().unwrap_or(program)) else {
                continue;
            };
            let measured = pid == me
                || (sources.node_config.as_deref())
                    .is_some_and(|config| role_of(&argv, config).is_some())
                || group.as_ref().is_some_and(|group| {
                    read(entry.path().join("cgroup")).is_some_and(|text| text.contains(group))
                });
            if measured {
                continue;
            }
            if what == "build" {
                let ticks = read(entry.path().join("stat")).and_then(|stat| stat_ticks(&stat));
                builds.insert(pid, ticks.unwrap_or(0));
                compilers.push((what, (*program).to_owned()));
            } else {
                found.push((what, (*program).to_owned()));
            }
        }
        let now = Instant::now();
        let used = self.at.map_or(0.0, |at| {
            cpus_used(&self.builds, &builds, now.duration_since(at).as_secs_f64())
        });
        if used > BUSY_BUILD {
            found.append(&mut compilers);
        }
        (self.builds, self.at) = (builds, Some(now));
        found
    }
}

/// The CPUs that the processes of `now` used over `seconds`, where `before` has the ticks of those
/// that ran then. A compiler that came since used all it has since.
fn cpus_used(before: &AHashMap<u32, u64>, now: &AHashMap<u32, u64>, seconds: f64) -> f64 {
    let ticks: u64 = now
        .iter()
        .map(|(pid, ticks)| ticks.saturating_sub(before.get(pid).copied().unwrap_or(0)))
        .sum();
    ticks as f64 / TICKS / seconds.max(1e-3)
}

/// The time that each vCPU of the node's guests ran and waited for a CPU, in nanoseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VcpuTimes(BTreeMap<u32, (u64, u64)>, u64);

/// The run and wait time of a `/proc/<pid>/task/<tid>/schedstat`.
pub fn schedstat(text: &str) -> Option<(u64, u64)> {
    let mut fields = text.split_whitespace();
    Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
}

/// How long the vCPUs waited, of the time that they wanted to run.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct VcpuWait {
    /// The vCPUs that ran.
    pub vcpus: usize,
    /// The CPUs that they had, and those that they waited for.
    pub ran_cpus: f64,
    pub waited_cpus: f64,
    /// The wait over the run time, in percent. `None` where the kernel does not count it.
    pub wait_percent: Option<f64>,
    /// The same of single vCPUs.
    pub wait_percent_p50: Option<f64>,
    pub wait_percent_p99: Option<f64>,
}

impl VcpuTimes {
    /// Reads the vCPU threads of the VMMs in the node's leaves.
    pub fn take(sources: &Sources) -> Self {
        let mut times = VcpuTimes::default();
        let uptime = read("/proc/uptime").unwrap_or_default();
        let seconds = uptime.split_whitespace().next().unwrap_or_default();
        times.1 = (seconds.parse::<f64>().unwrap_or(0.0) * 1e9) as u64;
        let leaves = (sources.cgroup.as_ref())
            .and_then(|cgroup| std::fs::read_dir(cgroup.join("vms")).ok())
            .into_iter()
            .flat_map(|leaves| leaves.flatten());
        for pid in leaves.flat_map(|leaf| procs(&leaf.path())) {
            let tasks = std::fs::read_dir(format!("/proc/{pid}/task"));
            for task in tasks.into_iter().flat_map(|tasks| tasks.flatten()) {
                let path = task.path();
                let is_vcpu = read(path.join("comm")).is_some_and(|name| is_vcpu_thread(&name));
                let id = (task.file_name().to_str()).and_then(|name| name.parse().ok());
                if let (true, Some(id)) = (is_vcpu, id)
                    && let Some(time) = read(path.join("schedstat")).and_then(|s| schedstat(&s))
                {
                    times.0.insert(id, time);
                }
            }
        }
        times
    }

    /// What the vCPUs that were there at both readings waited since `before`.
    pub fn since(&self, before: &VcpuTimes) -> VcpuWait {
        let percent = |wait: u64, run: u64| wait as f64 / run as f64 * 100.0;
        let (mut run, mut wait) = (0, 0);
        let mut single = Vec::new();
        for (id, (run_now, wait_now)) in &self.0 {
            let Some((run_then, wait_then)) = before.0.get(id) else {
                continue;
            };
            let ran = run_now.saturating_sub(*run_then);
            let waited = wait_now.saturating_sub(*wait_then);
            if ran > 0 {
                single.push(percent(waited, ran));
            }
            run += ran;
            wait += waited;
        }
        single.sort_by(f64::total_cmp);
        let at = |share: f64| {
            let rank = (share * single.len() as f64).ceil() as usize;
            single.get(rank.saturating_sub(1)).copied()
        };
        let nanos = self.1.saturating_sub(before.1).max(1) as f64;
        VcpuWait {
            vcpus: single.len(),
            ran_cpus: run as f64 / nanos,
            waited_cpus: wait as f64 / nanos,
            // A kernel that does not count it says 0 of both.
            wait_percent: (run > 0).then(|| percent(wait, run)),
            wait_percent_p50: at(0.50),
            wait_percent_p99: at(0.99),
        }
    }
}

#[cfg(test)]
#[path = "beside.test.rs"]
mod tests;
