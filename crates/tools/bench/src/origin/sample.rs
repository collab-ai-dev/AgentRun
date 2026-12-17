//! What the bench samples around a burst: the consumer's metrics from both its processes, the
//! host's memory and the processes' own statistics where the bench runs on the consumer's host,
//! the remote process's CPU time where a command reads it, and, where a command names the
//! remote process, its peak memory and threads over the burst and its read-back.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::levels::metrics::{Scrape, parse};
use serde::Serialize;

use crate::origin::http;

/// One sample.
#[derive(Clone, Debug)]
pub struct Sample {
    pub control: Scrape,
    pub remote: Scrape,
    pub host: Option<HostMemory>,
    pub processes: Vec<ProcessStat>,
    pub remote_cpu_secs: Option<f64>,
}

/// The host's memory, from `/proc/meminfo`, in KiB.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct HostMemory {
    pub total_kib: u64,
    pub available_kib: u64,
    pub shmem_kib: u64,
}

/// A node process's statistics, from `/proc/<pid>`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ProcessStat {
    pub pid: u32,
    pub form: String,
    pub rss_kib: u64,
    /// The proportional set, from `smaps_rollup`; none where it does not read.
    pub pss_kib: Option<u64>,
    pub threads: u64,
}

/// Where the samples are read from.
pub struct Sources {
    pub control: SocketAddr,
    pub control_token: String,
    pub remote: SocketAddr,
    pub host_memory: bool,
    pub remote_cpu_command: Option<String>,
}

impl std::fmt::Debug for Sources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sources")
            .field("control", &self.control)
            .field("remote", &self.remote)
            .finish_non_exhaustive()
    }
}

/// A scrape, or an empty one where the process does not answer: a sample never ends a run.
async fn scrape(address: SocketAddr, token: Option<&str>) -> Scrape {
    match http::once(
        address,
        "GET",
        "/metrics",
        token,
        None,
        Duration::from_secs(30),
    )
    .await
    {
        Ok(answer) if answer.ok() => parse(&answer.text()),
        _ => Scrape::new(),
    }
}

/// Reads one sample.
pub async fn take(sources: &Sources) -> Sample {
    let (control, remote) = tokio::join!(
        scrape(sources.control, Some(&sources.control_token)),
        scrape(sources.remote, None),
    );
    let remote_cpu_secs = match &sources.remote_cpu_command {
        Some(command) => tokio::process::Command::new("sh")
            .arg("-c")
            .arg(command)
            .output()
            .await
            .ok()
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .and_then(|text| text.trim().parse::<f64>().ok()),
        None => None,
    };
    Sample {
        control,
        remote,
        host: if sources.host_memory {
            host_memory()
        } else {
            None
        },
        processes: node_processes(),
        remote_cpu_secs,
    }
}

/// The value of `key` in a `/proc` `Key:   value kB` text.
pub fn field_kib(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let rest = line.strip_prefix(key)?.strip_prefix(':')?;
        rest.split_whitespace().next()?.parse().ok()
    })
}

/// The host's memory.
pub fn host_memory() -> Option<HostMemory> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    Some(HostMemory {
        total_kib: field_kib(&text, "MemTotal")?,
        available_kib: field_kib(&text, "MemAvailable")?,
        shmem_kib: field_kib(&text, "Shmem").unwrap_or(0),
    })
}

/// The form of an `agentrund` command line: its subcommand, the first word after the program,
/// or `control` where the first word is a flag.
pub fn form_of(argv: &[&str]) -> Option<String> {
    let program = argv.first()?;
    if !program
        .rsplit('/')
        .next()
        .is_some_and(|name| name == "agentrund")
    {
        return None;
    }
    Some(match argv.get(1) {
        Some(word) if !word.starts_with('-') => (*word).to_owned(),
        _ => "control".to_owned(),
    })
}

/// The statistics of every `agentrund` process this host runs; none off Linux.
fn node_processes() -> Vec<ProcessStat> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut stats = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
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
        let Some(form) = form_of(&argv) else {
            continue;
        };
        let status = std::fs::read_to_string(entry.path().join("status")).unwrap_or_default();
        let pss = std::fs::read_to_string(entry.path().join("smaps_rollup"))
            .ok()
            .and_then(|text| field_kib(&text, "Pss"));
        stats.push(ProcessStat {
            pid,
            form,
            rss_kib: field_kib(&status, "VmRSS").unwrap_or(0),
            pss_kib: pss,
            threads: field_kib(&status, "Threads").unwrap_or(0),
        });
    }
    stats.sort_by_key(|stat| stat.pid);
    stats
}

#[cfg(test)]
#[path = "sample.test.rs"]
mod tests;

/// How often the peak's sampler reads the remote process's proportional set.
const PEAK_EVERY: Duration = Duration::from_secs(1);

/// The VMM programs, by the last part of the path a process was started as: a kernel name is cut
/// to 15 bytes, so a process is never matched by it.
pub const VMM_PROGRAMS: [&str; 2] = ["firecracker", "cloud-hypervisor"];

/// The consumer's remote process from a burst's start to the end of its read-back, read from
/// `/proc`: its peak resident set (the kernel's high-water mark, reset as the burst starts), the
/// highest proportional set a sampler read every second, its threads by name at rest and at that
/// peak, its context switches over the span, the host's kernel stacks and slab before and after,
/// its TLB shootdowns, and the context switches of the guests' vCPU threads at the end.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Peak {
    pub pid: u32,
    pub rss_at_rest_kib: Option<u64>,
    pub hwm_kib: Option<u64>,
    pub pss_peak_kib: Option<u64>,
    /// The proportional set's readings the peak is the highest of.
    pub pss_samples: usize,
    pub threads_at_rest: BTreeMap<String, u64>,
    pub threads_at_peak: BTreeMap<String, u64>,
    pub voluntary_switches: Option<u64>,
    pub involuntary_switches: Option<u64>,
    pub kernel_stack_kib_before: Option<u64>,
    pub kernel_stack_kib_after: Option<u64>,
    pub slab_kib_before: Option<u64>,
    pub slab_kib_after: Option<u64>,
    pub tlb_shootdowns: Option<u64>,
    /// Summed over every vCPU thread of every VMM on the host at the end: the guests the burst
    /// restored were born in it.
    pub vcpu_voluntary_switches: Option<u64>,
    pub vcpu_involuntary_switches: Option<u64>,
}

/// The process ID the command prints.
pub async fn pid_of(command: &str) -> Result<u32, String> {
    let output = tokio::process::Command::new("sh")
        .arg("-c")
        .arg(command)
        .output()
        .await
        .map_err(|error| format!("`{command}`: {error}"))?;
    if !output.status.success() {
        return Err(format!("`{command}` exited {}", output.status));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.split_whitespace()
        .next()
        .and_then(|word| word.parse().ok())
        .ok_or_else(|| format!("`{command}` printed no process ID: {:?}", text.trim()))
}

/// The TLB shootdowns `/proc/interrupts` counts, summed over the CPUs.
pub fn tlb_shootdowns(text: &str) -> Option<u64> {
    let line = text
        .lines()
        .map(str::trim_start)
        .find(|line| line.starts_with("TLB:"))?;
    Some(
        line["TLB:".len()..]
            .split_whitespace()
            .map_while(|word| word.parse::<u64>().ok())
            .sum(),
    )
}

/// A thread's name less its trailing number, so a pool's threads count together.
pub fn thread_class(name: &str) -> String {
    let class = name.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '-' | '_' | ' '));
    let class = if class.is_empty() { name } else { class };
    class.to_owned()
}

/// Whether a thread's name is a VMM's vCPU thread's.
pub fn is_vcpu_thread(name: &str) -> bool {
    name.starts_with("fc_vcpu") || name.starts_with("vcpu")
}

fn proc_text(path: String) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// The threads of `pid` by their class.
fn threads_by_name(pid: u32) -> BTreeMap<String, u64> {
    let mut names = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
        return names;
    };
    for entry in entries.flatten() {
        if let Ok(comm) = std::fs::read_to_string(entry.path().join("comm")) {
            *names.entry(thread_class(comm.trim())).or_insert(0) += 1;
        }
    }
    names
}

/// The argument vector of `pid`, as its command line holds it.
fn argv_of(pid: &str) -> Vec<String> {
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .map(|cmdline| {
            cmdline
                .split(|byte| *byte == 0)
                .filter(|word| !word.is_empty())
                .map(|word| String::from_utf8_lossy(word).into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether a process started as `argv` is a VMM.
pub fn is_vmm(argv: &[String]) -> bool {
    argv.first()
        .and_then(|program| program.rsplit('/').next())
        .is_some_and(|name| VMM_PROGRAMS.contains(&name))
}

/// The VMM processes this host runs; none off Linux.
pub fn vmm_processes() -> Vec<u32> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut pids: Vec<u32> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| is_vmm(&argv_of(&pid.to_string())))
        .collect();
    pids.sort_unstable();
    pids
}

/// The context switches of every vCPU thread of every VMM on the host, voluntary and not.
fn vcpu_switches() -> (Option<u64>, Option<u64>) {
    let (mut voluntary, mut involuntary, mut seen) = (0, 0, false);
    for pid in vmm_processes() {
        let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
            continue;
        };
        for task in tasks.flatten() {
            let named = std::fs::read_to_string(task.path().join("comm"))
                .is_ok_and(|comm| is_vcpu_thread(comm.trim()));
            if !named {
                continue;
            }
            let status = std::fs::read_to_string(task.path().join("status")).unwrap_or_default();
            voluntary += field_kib(&status, "voluntary_ctxt_switches").unwrap_or(0);
            involuntary += field_kib(&status, "nonvoluntary_ctxt_switches").unwrap_or(0);
            seen = true;
        }
    }
    if seen {
        (Some(voluntary), Some(involuntary))
    } else {
        (None, None)
    }
}

/// The watch of the remote process's peak over a burst.
#[derive(Debug)]
pub struct PeakWatch {
    peak: Peak,
    switches: (Option<u64>, Option<u64>),
    tlb: Option<u64>,
    stop: Arc<AtomicBool>,
    sampler: tokio::task::JoinHandle<(Option<u64>, BTreeMap<String, u64>, usize)>,
}

impl PeakWatch {
    /// Resets the high-water mark of `pid` and starts the sampler. A mark that cannot be reset
    /// fails, since the figure would then be the process's whole life's.
    pub fn start(pid: u32) -> Result<PeakWatch, String> {
        let status = proc_text(format!("/proc/{pid}/status"))
            .ok_or_else(|| format!("/proc/{pid}/status cannot be read"))?;
        // Writing 5 to clear_refs resets the peak resident set the kernel keeps as VmHWM.
        std::fs::write(format!("/proc/{pid}/clear_refs"), "5")
            .map_err(|error| format!("/proc/{pid}/clear_refs cannot be written: {error}"))?;
        let meminfo = proc_text("/proc/meminfo".to_owned()).unwrap_or_default();
        let peak = Peak {
            pid,
            rss_at_rest_kib: field_kib(&status, "VmRSS"),
            threads_at_rest: threads_by_name(pid),
            kernel_stack_kib_before: field_kib(&meminfo, "KernelStack"),
            slab_kib_before: field_kib(&meminfo, "Slab"),
            ..Peak::default()
        };
        let switches = (
            field_kib(&status, "voluntary_ctxt_switches"),
            field_kib(&status, "nonvoluntary_ctxt_switches"),
        );
        let tlb = proc_text("/proc/interrupts".to_owned())
            .as_deref()
            .and_then(tlb_shootdowns);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let sampler = tokio::spawn(async move {
            let (mut highest, mut at_peak, mut samples) = (None::<u64>, BTreeMap::new(), 0);
            loop {
                let pss = proc_text(format!("/proc/{pid}/smaps_rollup"))
                    .as_deref()
                    .and_then(|text| field_kib(text, "Pss"));
                if let Some(pss) = pss {
                    samples += 1;
                    if highest.is_none_or(|high| pss > high) {
                        highest = Some(pss);
                        at_peak = threads_by_name(pid);
                    }
                }
                if stopped.load(Ordering::Acquire) {
                    break;
                }
                tokio::time::sleep(PEAK_EVERY).await;
            }
            (highest, at_peak, samples)
        });
        Ok(PeakWatch {
            peak,
            switches,
            tlb,
            stop,
            sampler,
        })
    }

    /// Stops the sampler and reads the peak.
    pub async fn stop(self) -> Peak {
        self.stop.store(true, Ordering::Release);
        let mut peak = self.peak;
        if let Ok((highest, at_peak, samples)) = self.sampler.await {
            peak.pss_peak_kib = highest;
            peak.threads_at_peak = at_peak;
            peak.pss_samples = samples;
        }
        let pid = peak.pid;
        let status = proc_text(format!("/proc/{pid}/status")).unwrap_or_default();
        peak.hwm_kib = field_kib(&status, "VmHWM");
        let delta = |after: Option<u64>, before: Option<u64>| {
            after
                .zip(before)
                .map(|(end, start)| end.saturating_sub(start))
        };
        peak.voluntary_switches = delta(
            field_kib(&status, "voluntary_ctxt_switches"),
            self.switches.0,
        );
        peak.involuntary_switches = delta(
            field_kib(&status, "nonvoluntary_ctxt_switches"),
            self.switches.1,
        );
        let meminfo = proc_text("/proc/meminfo".to_owned()).unwrap_or_default();
        peak.kernel_stack_kib_after = field_kib(&meminfo, "KernelStack");
        peak.slab_kib_after = field_kib(&meminfo, "Slab");
        peak.tlb_shootdowns = delta(
            proc_text("/proc/interrupts".to_owned())
                .as_deref()
                .and_then(tlb_shootdowns),
            self.tlb,
        );
        let (voluntary, involuntary) = vcpu_switches();
        peak.vcpu_voluntary_switches = voluntary;
        peak.vcpu_involuntary_switches = involuntary;
        peak
    }
}
