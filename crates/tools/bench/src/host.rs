//! What a report records of its host: the machine, its pressure stall and the other runs on it.

use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The machine a run measured on.
#[derive(Clone, Debug, Serialize)]
pub struct Host {
    pub os: &'static str,
    pub arch: &'static str,
    pub cpu_model: Option<String>,
    pub cores: usize,
    pub memory_bytes: Option<u64>,
    pub kernel: Option<String>,
    /// Whether the host is itself a guest of a hypervisor; `None` when it could not be told.
    pub nested_guest: Option<bool>,
    /// Whether the operator attested the host exclusive.
    pub attested_exclusive: bool,
    /// Whether the run shared the host: every run whose authority is not `exclusive`.
    pub shared: bool,
}

impl Host {
    /// Reads the machine.
    pub fn read(attested_exclusive: bool) -> Self {
        Self {
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            cpu_model: cpu_model(),
            cores: std::thread::available_parallelism().map_or(1, usize::from),
            memory_bytes: memory_bytes(),
            kernel: kernel_release(),
            nested_guest: nested_guest(),
            attested_exclusive,
            shared: true,
        }
    }

    /// The key a baseline is filed under: a digest of the CPU model, the core count, the kernel's
    /// major and minor version, and the concurrency of the level measured.
    pub fn key(&self, concurrency: u32) -> String {
        let kernel = self.kernel.as_deref().map(major_minor).unwrap_or_default();
        let text = format!(
            "cpu={}\ncores={}\nkernel={}\nconcurrency={}\n",
            self.cpu_model.as_deref().unwrap_or("unknown"),
            self.cores,
            kernel,
            concurrency
        );
        hex::encode(Sha256::digest(text.as_bytes()))
    }
}

/// The resident memory of this process, in KiB; `None` where `ps` does not say.
pub fn resident_kib() -> Option<f64> {
    let pid = std::process::id().to_string();
    command_output("ps", &["-o", "rss=", "-p", &pid])?
        .trim()
        .parse()
        .ok()
}

/// The major and minor version of a kernel release: `6.8` of `6.8.0-45-generic`.
fn major_minor(release: &str) -> String {
    release
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .take(2)
        .collect::<Vec<_>>()
        .join(".")
}

fn read_text(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// The trimmed standard output of a command that succeeded.
pub fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn cpu_model() -> Option<String> {
    if cfg!(target_os = "linux") {
        read_text("/proc/cpuinfo").and_then(|text| cpuinfo_field(&text, "model name"))
    } else if cfg!(target_os = "macos") {
        command_output("sysctl", &["-n", "machdep.cpu.brand_string"])
    } else {
        None
    }
}

fn memory_bytes() -> Option<u64> {
    if cfg!(target_os = "linux") {
        read_text("/proc/meminfo").and_then(|text| meminfo_total(&text))
    } else if cfg!(target_os = "macos") {
        command_output("sysctl", &["-n", "hw.memsize"]).and_then(|text| text.parse().ok())
    } else {
        None
    }
}

fn kernel_release() -> Option<String> {
    if cfg!(target_os = "linux") {
        read_text("/proc/sys/kernel/osrelease").map(|text| text.trim().to_owned())
    } else if cfg!(target_os = "macos") {
        command_output("sysctl", &["-n", "kern.osrelease"])
    } else {
        None
    }
}

/// Names of hypervisors as the firmware tables report them.
const HYPERVISOR_PRODUCTS: &[&str] = &[
    "KVM",
    "QEMU",
    "VMware",
    "VirtualBox",
    "Virtual Machine",
    "Google Compute Engine",
    "HVM domU",
    "Cloud Hypervisor",
    "Firecracker",
    "Parallels",
    "BHYVE",
];

fn nested_guest() -> Option<bool> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let cpuinfo = read_text("/proc/cpuinfo")?;
    if cpuinfo_has_flag(&cpuinfo, "hypervisor") {
        return Some(true);
    }
    if read_text("/sys/hypervisor/type").is_some_and(|text| !text.trim().is_empty()) {
        return Some(true);
    }
    let firmware = ["product_name", "sys_vendor"]
        .iter()
        .filter_map(|name| read_text(&format!("/sys/class/dmi/id/{name}")))
        .any(|text| HYPERVISOR_PRODUCTS.iter().any(|p| text.contains(p)));
    Some(firmware)
}

/// The value of the first `field : value` line of `/proc/cpuinfo`.
pub fn cpuinfo_field(cpuinfo: &str, field: &str) -> Option<String> {
    cpuinfo.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        (name.trim() == field).then(|| value.trim().to_owned())
    })
}

/// Whether a `flags` line of `/proc/cpuinfo` names `flag`.
pub fn cpuinfo_has_flag(cpuinfo: &str, flag: &str) -> bool {
    cpuinfo_field(cpuinfo, "flags").is_some_and(|flags| flags.split_whitespace().any(|f| f == flag))
}

/// `MemTotal` of `/proc/meminfo`, in bytes.
pub fn meminfo_total(meminfo: &str) -> Option<u64> {
    let kib: u64 = cpuinfo_field(meminfo, "MemTotal")?
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    kib.checked_mul(1024)
}

/// One line of a pressure stall file: the share of time stalled over 10, 60 and 300 s, in
/// percent, and the total stall in microseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StallLine {
    pub avg10: f64,
    pub avg60: f64,
    pub avg300: f64,
    pub total_us: u64,
}

/// One pressure stall file: time some tasks stalled, and time all non-idle tasks stalled.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stall {
    pub some: StallLine,
    pub full: Option<StallLine>,
}

/// The host's CPU and I/O pressure stall at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pressure {
    pub cpu: Option<Stall>,
    pub io: Option<Stall>,
}

impl Pressure {
    /// Reads `/proc/pressure/{cpu,io}`; `None` where the host has no such files.
    pub fn read() -> Option<Self> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let read = |name: &str| {
            read_text(&format!("/proc/pressure/{name}")).and_then(|text| parse_stall(&text))
        };
        Some(Self {
            cpu: read("cpu"),
            io: read("io"),
        })
    }

    /// Whether both files were read.
    pub fn complete(&self) -> bool {
        self.cpu.is_some() && self.io.is_some()
    }
}

/// Parses a pressure stall file.
pub fn parse_stall(text: &str) -> Option<Stall> {
    let mut some = None;
    let mut full = None;
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let kind = words.next()?;
        let mut parsed = StallLine::default();
        for word in words {
            let (key, value) = word.split_once('=')?;
            match key {
                "avg10" => parsed.avg10 = value.parse().ok()?,
                "avg60" => parsed.avg60 = value.parse().ok()?,
                "avg300" => parsed.avg300 = value.parse().ok()?,
                "total" => parsed.total_us = value.parse().ok()?,
                _ => {}
            }
        }
        match kind {
            "some" => some = Some(parsed),
            "full" => full = Some(parsed),
            _ => {}
        }
    }
    Some(Stall { some: some?, full })
}

/// The share of a run's wall time some tasks stalled, from the totals at its start and end.
pub fn stall_ratio(start: Option<&Stall>, end: Option<&Stall>, wall_us: u64) -> Option<f64> {
    let (start, end) = (start?, end?);
    let stalled = end.some.total_us.checked_sub(start.some.total_us)?;
    (wall_us > 0).then(|| stalled as f64 / wall_us as f64)
}

/// The change of `some total=` over a run's wall time, in parts per million.
pub fn stall_ppm(start: Option<&Stall>, end: Option<&Stall>, wall_us: u64) -> Option<u64> {
    stall_ratio(start, end, wall_us).map(|ratio| (ratio * 1_000_000.0).round() as u64)
}

/// The CPU and I/O stall of a run, in parts per million of its wall time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StallPpm {
    pub cpu: u64,
    pub io: u64,
}

impl StallPpm {
    /// The stall between two readings `wall_us` apart; `None` unless both files read at both.
    pub fn between(start: Option<&Pressure>, end: Option<&Pressure>, wall_us: u64) -> Option<Self> {
        let (start, end) = (start?, end?);
        Some(Self {
            cpu: stall_ppm(start.cpu.as_ref(), end.cpu.as_ref(), wall_us)?,
            io: stall_ppm(start.io.as_ref(), end.io.as_ref(), wall_us)?,
        })
    }
}

/// `MemAvailable` of `/proc/meminfo`, in bytes.
pub fn meminfo_available(meminfo: &str) -> Option<u64> {
    let kib: u64 = cpuinfo_field(meminfo, "MemAvailable")?
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    kib.checked_mul(1024)
}

/// The host's available memory now, in bytes; `None` where the host has no `/proc/meminfo`.
pub fn mem_available() -> Option<u64> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    read_text("/proc/meminfo").and_then(|text| meminfo_available(&text))
}

/// A process of another run seen on the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SeenProcess {
    pub pid: u32,
    pub name: String,
}

/// The executables whose processes make a host shared: VMMs, nodes and other benches.
const WATCHED: &[&str] = &[
    "firecracker",
    "cloud-hypervisor",
    "agentrund",
    "agentrun-bench",
    "agentrun-bench-density",
];

/// The processes of other runs on the host, matched by executable path (a kernel process name
/// is cut to 15 bytes); `None` where the process table cannot be read.
pub fn other_runs() -> Option<Vec<SeenProcess>> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let me = std::process::id();
    let entries = std::fs::read_dir("/proc").ok()?;
    let mut seen = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        if pid == me {
            continue;
        }
        if let Some(name) = executable_name(&entry.path())
            && WATCHED.contains(&name.as_str())
        {
            seen.push(SeenProcess { pid, name });
        }
    }
    seen.sort_by_key(|process| process.pid);
    Some(seen)
}

/// The file name of a process's executable: its `exe` link, or the first word of its command
/// line where the link cannot be read.
fn executable_name(proc_dir: &Path) -> Option<String> {
    let path = match std::fs::read_link(proc_dir.join("exe")) {
        Ok(path) => path,
        Err(_) => {
            let cmdline = std::fs::read(proc_dir.join("cmdline")).ok()?;
            let first = cmdline.split(|b| *b == 0).next()?;
            std::path::PathBuf::from(String::from_utf8_lossy(first).into_owned())
        }
    };
    let name = path.file_name()?.to_string_lossy();
    Some(name.trim_end_matches(" (deleted)").to_owned())
}

#[cfg(test)]
#[path = "host.test.rs"]
mod tests;
