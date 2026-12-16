//! What the bench samples around a burst: the consumer's metrics from both its processes, the
//! host's memory and the processes' own statistics where the bench runs on the consumer's host,
//! and the remote process's CPU time where a command reads it.

use std::net::SocketAddr;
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
