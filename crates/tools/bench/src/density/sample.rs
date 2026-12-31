//! What the sandboxes of a node cost its host: samples of the host, of each VMM's cgroup leaf and
//! of the node's own processes, and what a sandbox costs between two of them.
//!
//! - Two views of a guest's memory, always both. The host's is the fall of its available memory:
//!   it holds everything, and also page cache that others brought or dropped. The leaves' is what
//!   the VMMs' cgroups are charged: page cache that guests share is charged once, to the first
//!   that read it. The leaves' view is the density.
//! - The stock of empty VMMs is no guest: its leaves are told apart by their run directories, never
//!   by their size.
//! - A guest's CPU time is read from the parent of the leaves, which keeps the time of those that
//!   ended.

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use agentrun_identity::BackendId;
use agentrun_vmm_driver::jail::run_dir::RunDir;
use serde::Serialize;

use crate::host::parse_stall;
use crate::origin::sample::{field_kib, form_of, thread_class};

const MIB: f64 = (1u64 << 20) as f64;

/// The fields of `/proc/meminfo` that a sample keeps.
const MEMINFO: [&str; 15] = [
    "MemTotal",
    "MemFree",
    "MemAvailable",
    "Buffers",
    "Cached",
    "AnonPages",
    "Mapped",
    "Shmem",
    "SReclaimable",
    "SUnreclaim",
    "KernelStack",
    "PageTables",
    "SecPageTables",
    "Percpu",
    "SwapFree",
];

/// Where a run reads the node from. What is not named is not read.
#[derive(Clone, Debug, Default)]
pub struct Sources {
    /// The node's system directory, whose run directories tell empty stock from guests.
    pub system_dir: Option<PathBuf>,
    /// The node's cgroup, whose child `vms` holds one leaf for each VMM.
    pub cgroup: Option<PathBuf>,
    /// The node's configuration file, which its processes name on their command lines.
    pub node_config: Option<PathBuf>,
    /// How many VMMs are looked at closely at the end of a window.
    pub closely: usize,
}

/// The host's processor time, in clock ticks since its boot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub cpus: u64,
    pub busy: u64,
    pub guest: u64,
    pub system: u64,
    pub idle: u64,
}

impl CpuTimes {
    /// The times of a `/proc/stat`. A guest's time is a part of the user time, and is counted once;
    /// a CPU that waits for a disk is idle.
    pub fn parse(stat: &str) -> Option<Self> {
        let line = stat.lines().find_map(|line| line.strip_prefix("cpu "))?;
        let ticks: Vec<u64> = line
            .split_whitespace()
            .map_while(|word| word.parse().ok())
            .collect();
        let [user, nice, system, idle, iowait, irq, softirq, ..] = ticks.as_slice() else {
            return None;
        };
        let at = |index: usize| ticks.get(index).copied().unwrap_or(0);
        let cpus = stat
            .lines()
            .filter(|line| {
                line.strip_prefix("cpu")
                    .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
            })
            .count() as u64;
        Some(CpuTimes {
            cpus,
            busy: user + nice + system + irq + softirq,
            guest: at(8) + at(9),
            system: system + irq + softirq,
            idle: idle + iowait,
        })
    }

    /// How many CPUs `ticks` of the time between two readings were.
    fn cpus_of(&self, before: &CpuTimes, ticks: u64) -> f64 {
        let passed = (self.busy + self.idle).saturating_sub(before.busy + before.idle);
        if passed == 0 {
            return 0.0;
        }
        ticks as f64 / passed as f64 * self.cpus as f64
    }

    /// The CPUs in use between `before` and this reading.
    pub fn since(&self, before: &CpuTimes) -> CpuUse {
        let of = |after: u64, before_ticks: u64| {
            tenth(self.cpus_of(before, after.saturating_sub(before_ticks)))
        };
        CpuUse {
            busy: of(self.busy, before.busy),
            guest: of(self.guest, before.guest),
            system: of(self.system, before.system),
            idle: of(self.idle, before.idle),
        }
    }
}

/// How many of the host's CPUs were in use over a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct CpuUse {
    pub busy: f64,
    pub guest: f64,
    pub system: f64,
    pub idle: f64,
}

/// What the series of a run reads every few seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vitals {
    /// When the reading ended, in seconds from before the burst.
    pub at_secs: f64,
    pub meminfo_kib: BTreeMap<String, u64>,
    pub cpu: CpuTimes,
    pub pressure_cpu_some_avg10: Option<f64>,
    pub pressure_memory_some_avg10: Option<f64>,
    /// How long KVM looked for work of a vCPU that had none, since the host's start, in
    /// nanoseconds; none where its counters are not mounted.
    pub halt_poll_ns: Option<u64>,
}

/// The time of KVM's looks for work that found some, and of those that did not.
fn halt_poll_ns() -> Option<u64> {
    let of = |what: &str| {
        read(format!("/sys/kernel/debug/kvm/halt_poll_{what}_ns"))?
            .trim()
            .parse::<u64>()
            .ok()
    };
    Some(of("success")? + of("fail")?)
}

pub(super) fn read(path: impl AsRef<Path>) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// The fields of a `/proc/meminfo` that a sample keeps, by name.
pub fn meminfo_of(text: &str) -> BTreeMap<String, u64> {
    MEMINFO
        .iter()
        .filter_map(|name| Some(((*name).to_owned(), field_kib(text, name)?)))
        .collect()
}

impl Vitals {
    /// The host now. Off Linux there is nothing to read.
    pub fn take(began: Instant) -> Self {
        let pressure = |name: &str| {
            read(format!("/proc/pressure/{name}"))
                .and_then(|text| parse_stall(&text))
                .map(|stall| stall.some.avg10)
        };
        let meminfo_kib = meminfo_of(&read("/proc/meminfo").unwrap_or_default());
        let cpu = read("/proc/stat")
            .and_then(|text| CpuTimes::parse(&text))
            .unwrap_or_default();
        Vitals {
            meminfo_kib,
            cpu,
            pressure_cpu_some_avg10: pressure("cpu"),
            pressure_memory_some_avg10: pressure("memory"),
            halt_poll_ns: halt_poll_ns(),
            at_secs: hundredth(began.elapsed().as_secs_f64()),
        }
    }

    /// A field of the host's memory, in bytes.
    fn memory(&self, name: &str) -> u64 {
        self.meminfo_kib.get(name).copied().unwrap_or(0) << 10
    }

    /// The share of the host's memory that is available, in percent.
    pub fn available_percent(&self) -> Option<f64> {
        let total = self.memory("MemTotal");
        (total > 0).then(|| self.memory("MemAvailable") as f64 / total as f64 * 100.0)
    }

    /// The reading as the log writes it, the CPUs counted since `before`.
    pub fn line(&self, before: &Vitals) -> VitalsLine {
        VitalsLine {
            at_secs: self.at_secs,
            meminfo_kib: self.meminfo_kib.clone(),
            cpu: self.cpu.since(&before.cpu),
            pressure_cpu_some_avg10: self.pressure_cpu_some_avg10,
            pressure_memory_some_avg10: self.pressure_memory_some_avg10,
        }
    }
}

/// One line of the series.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VitalsLine {
    pub at_secs: f64,
    pub meminfo_kib: BTreeMap<String, u64>,
    pub cpu: CpuUse,
    pub pressure_cpu_some_avg10: Option<f64>,
    pub pressure_memory_some_avg10: Option<f64>,
}

/// The parts of a cgroup's memory, in bytes, from its `memory.stat`. The page cache includes the
/// shared memory, as the kernel counts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryParts {
    pub anon: u64,
    pub file: u64,
    pub shmem: u64,
    pub kernel: u64,
    /// The page tables that KVM keeps of the guest's memory.
    pub sec_pagetables: u64,
    pub pagetables: u64,
    pub slab_unreclaimable: u64,
    pub percpu: u64,
}

impl MemoryParts {
    /// Adds `other`'s parts to these.
    pub fn add(&mut self, other: &MemoryParts) {
        self.anon += other.anon;
        self.file += other.file;
        self.shmem += other.shmem;
        self.kernel += other.kernel;
        self.sec_pagetables += other.sec_pagetables;
        self.pagetables += other.pagetables;
        self.slab_unreclaimable += other.slab_unreclaimable;
        self.percpu += other.percpu;
    }
}

/// The value of `key` in a text of `key value` lines.
fn value_of(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let (name, value) = line.split_once(' ')?;
        (name == key).then(|| value.trim().parse().ok())?
    })
}

/// The parts of a `memory.stat`: its `kernel` where the kernel names a total, else the sum of its
/// kernel stacks, page tables, slab, per-CPU, socket and vmalloc memory.
pub fn memory_parts(stat: &str) -> MemoryParts {
    let value = |key: &str| value_of(stat, key);
    let kernel = value("kernel").unwrap_or_else(|| {
        [
            "kernel_stack",
            "pagetables",
            "slab",
            "percpu",
            "sock",
            "vmalloc",
        ]
        .into_iter()
        .filter_map(value)
        .sum()
    });
    let part = |key: &str| value(key).unwrap_or(0);
    MemoryParts {
        anon: part("anon"),
        file: part("file"),
        shmem: part("shmem"),
        kernel,
        sec_pagetables: part("sec_pagetables"),
        pagetables: part("pagetables"),
        slab_unreclaimable: part("slab_unreclaimable"),
        percpu: part("percpu"),
    }
}

/// How long a VMM the stock builds may stand with neither its pool marker nor an owner manifest:
/// a build reaches its marker well within it.
pub const BUILDING_AGE: Duration = Duration::from_secs(2);

/// Whether the VMM `backend` of the node over `system_dir` runs a VM at `now`: not while its run
/// directory keeps the stock's pool marker, nor while it holds no owner manifest and changed
/// within [`BUILDING_AGE`].
pub fn hosts_a_vm(system_dir: &Path, backend: BackendId, now: SystemTime) -> bool {
    let run = RunDir::new(system_dir, backend);
    if run.pool_marker().exists() {
        return false;
    }
    if run.owner_manifest().exists() {
        return true;
    }
    let changed = std::fs::metadata(run.path()).and_then(|meta| meta.modified());
    !changed.is_ok_and(|at| now.duration_since(at).unwrap_or_default() < BUILDING_AGE)
}

/// One VMM's cgroup leaf.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Leaf {
    pub current: u64,
    pub parts: MemoryParts,
    pub cpu_us: u64,
    /// The VMM runs no VM: it is of the stock.
    pub stock: bool,
}

impl Leaf {
    /// What the leaf is charged beside `guest` bytes of the guest's own memory and beside page
    /// cache, which goes when the host needs it. Memory in a memory file is counted as page cache
    /// too, and is the guest's.
    fn beside(&self, guest: u64) -> u64 {
        let cache = self.parts.file.saturating_sub(self.parts.shmem);
        self.current.saturating_sub(cache).saturating_sub(guest)
    }
}

/// A process, or the sum of several.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Process {
    pub count: u64,
    pub rss_kib: u64,
    pub rss_anon_kib: u64,
    pub rss_file_kib: u64,
    pub rss_shmem_kib: u64,
    pub pte_kib: u64,
    pub threads: u64,
    pub descriptors: u64,
    pub cpu_ticks: u64,
    pub pss_kib: u64,
}

impl Process {
    /// A process of its `/proc/<pid>/status`.
    pub fn of_status(status: &str) -> Self {
        let field = |name| field_kib(status, name).unwrap_or(0);
        Process {
            count: 1,
            rss_kib: field("VmRSS"),
            rss_anon_kib: field("RssAnon"),
            rss_file_kib: field("RssFile"),
            rss_shmem_kib: field("RssShmem"),
            pte_kib: field("VmPTE"),
            threads: field("Threads"),
            ..Process::default()
        }
    }

    fn read(pid: u32) -> Option<Self> {
        Some(Process {
            descriptors: std::fs::read_dir(format!("/proc/{pid}/fd"))
                .map_or(0, |entries| entries.count() as u64),
            ..Process::of_status(&read(format!("/proc/{pid}/status"))?)
        })
    }

    fn add(&mut self, other: &Process) {
        self.count += other.count;
        self.rss_kib += other.rss_kib;
        self.rss_anon_kib += other.rss_anon_kib;
        self.rss_file_kib += other.rss_file_kib;
        self.rss_shmem_kib += other.rss_shmem_kib;
        self.pte_kib += other.pte_kib;
        self.threads += other.threads;
        self.descriptors += other.descriptors;
        self.cpu_ticks += other.cpu_ticks;
        self.pss_kib += other.pss_kib;
    }
}

/// The user and system time of a `/proc/<pid>/stat`, in clock ticks. The process's name stands in
/// parentheses and may hold spaces and parentheses itself.
pub fn stat_ticks(stat: &str) -> Option<u64> {
    let (_, after) = stat.rsplit_once(')')?;
    let mut fields = after.split_whitespace().skip(11);
    let user: u64 = fields.next()?.parse().ok()?;
    let system: u64 = fields.next()?.parse().ok()?;
    Some(user + system)
}

/// A VMM looked at closely: what its pages share with others, and the time of its threads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Close {
    pub rss_kib: u64,
    pub pss_kib: u64,
    pub pss_anon_kib: u64,
    pub pss_file_kib: u64,
    pub private_kib: u64,
    /// The clock ticks of its threads, by what they do.
    pub threads: BTreeMap<String, u64>,
    /// The large files it maps, by what the host's page cache knows them as.
    pub files: BTreeSet<String>,
    /// What its leaf is charged beside the guest's own memory and the page cache: the overhead that
    /// a sandbox is sold with.
    pub beside_guest_kib: u64,
}

/// The least that one run of mappings covers to be a guest's memory.
const GUEST_MEMORY_BYTES: u64 = 64 << 20;

/// The pages of its own that a guest has, in KiB, of its VMM's `/proc/<pid>/smaps`. A guest's memory
/// is one run of mappings without a gap, however many pieces it is made of. An image that the guest
/// maps is such a run too, and has no pages of its own.
pub fn guest_pages_kib(smaps: &str) -> u64 {
    let (mut pages, mut run) = (0, (0u64, 0u64, 0u64));
    let mut end_run = |run: (u64, u64, u64)| {
        if run.1 - run.0 >= GUEST_MEMORY_BYTES {
            pages += run.2;
        }
    };
    let mut in_memory_file = false;
    for line in smaps.lines() {
        let mut fields = line.split_ascii_whitespace();
        let first = fields.next().unwrap_or_default();
        let bound = |hex| u64::from_str_radix(hex, 16).ok();
        let range = first
            .split_once('-')
            .and_then(|(start, end)| Some((bound(start)?, bound(end)?)));
        if let Some((start, end)) = range {
            if start != run.1 {
                end_run(run);
                run = (start, start, 0);
            }
            run.1 = end;
            in_memory_file = line.contains("/memfd:");
        } else if first == "Anonymous:" || (in_memory_file && first == "Rss:") {
            run.2 += fields.next().and_then(|kib| kib.parse().ok()).unwrap_or(0);
        }
    }
    end_run(run);
    pages
}

/// The least that a VMM maps of a file for the file to count: an image or a memory image, and not a
/// library.
const LARGE_FILE_BYTES: u64 = 16 << 20;

/// The files that `maps`, a `/proc/<pid>/maps`, holds [`LARGE_FILE_BYTES`] and more of, each with
/// the first range that maps it. Memory that has a name and no file is a guest's own.
pub fn large_files(maps: &str) -> Vec<&str> {
    let mut held: BTreeMap<(&str, &str), (u64, &str)> = BTreeMap::new();
    for line in maps.lines() {
        let mut fields = line.split_ascii_whitespace();
        let (Some(range), Some(device), Some(inode), Some(path)) =
            (fields.next(), fields.nth(2), fields.next(), fields.next())
        else {
            continue;
        };
        let bound = |hex| u64::from_str_radix(hex, 16).ok();
        let bytes = range
            .split_once('-')
            .and_then(|(start, end)| bound(end)?.checked_sub(bound(start)?));
        let own = path.starts_with("/memfd:") || path.starts_with("/dev/zero");
        if let Some(bytes) = bytes.filter(|_| path.starts_with('/') && !own) {
            held.entry((device, inode)).or_insert((0, range)).0 += bytes;
        }
    }
    held.into_values()
        .filter(|(bytes, _)| *bytes >= LARGE_FILE_BYTES)
        .map(|(_, range)| range)
        .collect()
}

/// What the page cache knows the file of the process `pid` at `range` as. Each jail has a node of
/// its own for a block device, so a device is told by its number and not by its node's inode.
fn file_id(pid: u32, range: &str) -> Option<String> {
    let file = std::fs::metadata(format!("/proc/{pid}/map_files/{range}")).ok()?;
    Some(if file.file_type().is_block_device() {
        format!("device {:x}", file.rdev())
    } else {
        format!("file {:x}:{}", file.dev(), file.ino())
    })
}

impl Close {
    /// The shares of a `/proc/<pid>/smaps_rollup`.
    pub fn of_rollup(rollup: &str) -> Self {
        let field = |name| field_kib(rollup, name).unwrap_or(0);
        Close {
            rss_kib: field("Rss"),
            pss_kib: field("Pss"),
            pss_anon_kib: field("Pss_Anon"),
            pss_file_kib: field("Pss_File"),
            private_kib: field("Private_Clean") + field("Private_Dirty"),
            ..Close::default()
        }
    }

    /// The VMM `pid` of `leaf`.
    fn read(pid: u32, leaf: &Leaf) -> Option<Self> {
        let mut close = Close::of_rollup(&read(format!("/proc/{pid}/smaps_rollup"))?);
        for task in std::fs::read_dir(format!("/proc/{pid}/task"))
            .ok()?
            .flatten()
        {
            let name = read(task.path().join("comm")).unwrap_or_default();
            let ticks = read(task.path().join("stat")).and_then(|stat| stat_ticks(&stat));
            *close.threads.entry(thread_class(name.trim())).or_default() += ticks.unwrap_or(0);
        }
        let maps = read(format!("/proc/{pid}/maps")).unwrap_or_default();
        close.files = (large_files(&maps).into_iter())
            .filter_map(|range| file_id(pid, range))
            .collect();
        let guest = guest_pages_kib(&read(format!("/proc/{pid}/smaps"))?) << 10;
        close.beside_guest_kib = leaf.beside(guest) >> 10;
        Some(close)
    }
}

/// The host, the VMMs and the node's own processes at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostSample {
    pub vitals: Vitals,
    /// Each VMM's leaf by its name.
    pub leaves: BTreeMap<String, Leaf>,
    /// The time of every VMM of the node, those that ended among them, in microseconds.
    pub vms_cpu_us: u64,
    /// The VMMs that run a VM, summed.
    pub vmms: Process,
    /// Some of them, by process ID.
    pub closely: BTreeMap<u32, Close>,
    /// The node's own processes by what they are.
    pub node: BTreeMap<String, Process>,
}

/// The processes of the cgroup at `path`.
pub(super) fn procs(path: &Path) -> Vec<u32> {
    read(path.join("cgroup.procs"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

/// At most `most` of `all`, spread evenly over them.
pub fn spread_over<T: Copy>(all: &[T], most: usize) -> Vec<T> {
    let kept = most.min(all.len());
    (0..kept)
        .filter_map(|at| all.get(at * all.len() / kept).copied())
        .collect()
}

impl HostSample {
    /// Reads the host and the node's `sources`; `closely` also looks at some VMMs closely, which
    /// walks their page tables and so is done at the ends of windows only.
    pub fn take(sources: &Sources, began: Instant, closely: bool) -> Self {
        let mut sample = HostSample::default();
        if let Some(cgroup) = &sources.cgroup {
            sample.read_vmms(sources, &cgroup.join("vms"), closely);
        }
        if let Some(config) = &sources.node_config {
            sample.node = node_processes(config);
        }
        // Last: the sample stands for the moment at which it ended.
        sample.vitals = Vitals::take(began);
        sample
    }

    fn read_vmms(&mut self, sources: &Sources, vms: &Path, closely: bool) {
        let cpu_of = |path: &Path| {
            read(path.join("cpu.stat"))
                .and_then(|text| value_of(&text, "usage_usec"))
                .unwrap_or(0)
        };
        self.vms_cpu_us = cpu_of(vms);
        let Ok(entries) = std::fs::read_dir(vms) else {
            return;
        };
        let now = SystemTime::now();
        let mut guests = Vec::new();
        for entry in entries.flatten().filter(|entry| entry.path().is_dir()) {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(current) =
                read(path.join("memory.current")).and_then(|text| text.trim().parse().ok())
            else {
                continue;
            };
            let pids = procs(&path);
            if pids.is_empty() {
                continue;
            }
            let stock = match (&sources.system_dir, BackendId::parse(&name)) {
                (Some(system_dir), Ok(backend)) => !hosts_a_vm(system_dir, backend, now),
                _ => false,
            };
            let parts = memory_parts(&read(path.join("memory.stat")).unwrap_or_default());
            let leaf = Leaf {
                current,
                parts,
                cpu_us: cpu_of(&path),
                stock,
            };
            if !stock {
                guests.push((name.clone(), pids));
            }
            self.leaves.insert(name, leaf);
        }
        guests.sort();
        let vmms: Vec<(u32, &String)> = (guests.iter())
            .flat_map(|(name, pids)| pids.iter().map(move |pid| (*pid, name)))
            .collect();
        for process in vmms.iter().filter_map(|(pid, _)| Process::read(*pid)) {
            self.vmms.add(&process);
        }
        if closely {
            self.closely = spread_over(&vmms, sources.closely)
                .into_iter()
                .filter_map(|(pid, name)| Some((pid, Close::read(pid, self.leaves.get(name)?)?)))
                .collect();
        }
    }

    /// The leaves of the VMMs that run a VM, summed.
    pub fn guests(&self) -> (usize, u64, MemoryParts) {
        let mut sum = (0, 0, MemoryParts::default());
        for leaf in self.leaves.values().filter(|leaf| !leaf.stock) {
            sum.0 += 1;
            sum.1 += leaf.current;
            sum.2.add(&leaf.parts);
        }
        sum
    }

    /// The empty VMMs of the stock: how many, and what their leaves are charged.
    pub fn stock(&self) -> (usize, u64) {
        let stock = self.leaves.values().filter(|leaf| leaf.stock);
        stock.fold((0, 0), |(count, bytes), leaf| {
            (count + 1, bytes + leaf.current)
        })
    }

    /// The sample as the report writes it, the CPUs counted since `before`.
    pub fn line(&self, before: &HostSample) -> SampleLine {
        let (guests, leaves_bytes, _) = self.guests();
        let (stock, stock_bytes) = self.stock();
        SampleLine {
            vitals: self.vitals.line(&before.vitals),
            vmms: guests,
            leaves_bytes,
            stock,
            stock_bytes,
        }
    }
}

/// A host sample as the report writes it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SampleLine {
    #[serde(flatten)]
    pub vitals: VitalsLine,
    pub vmms: usize,
    pub leaves_bytes: u64,
    pub stock: usize,
    pub stock_bytes: u64,
}

/// What a node's process is, from its arguments: `None` for a process of another node. A node's
/// processes name its configuration file with `--config`; an egress worker names a file of
/// settings below the node's directory.
pub fn role_of(argv: &[&str], config: &Path) -> Option<String> {
    let role = form_of(argv)?;
    let named = |flag: &str| {
        argv.iter().enumerate().find_map(|(at, word)| {
            match word.strip_prefix(flag)?.strip_prefix('=') {
                Some(value) => Some(Path::new(value)),
                None if *word == flag => argv.get(at + 1).map(Path::new),
                None => None,
            }
        })
    };
    let ours = named("--config").is_some_and(|path| path == config)
        || (config.parent())
            .is_some_and(|dir| named("--settings").is_some_and(|path| path.starts_with(dir)));
    ours.then_some(role)
}

/// The processes of the node whose configuration file is `config`, by what they are.
fn node_processes(config: &Path) -> BTreeMap<String, Process> {
    let mut found: BTreeMap<String, Process> = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return found;
    };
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
        let Some(role) = role_of(&argv, config) else {
            continue;
        };
        let Some(mut process) = Process::read(pid) else {
            continue;
        };
        process.pss_kib = read(entry.path().join("smaps_rollup"))
            .and_then(|text| field_kib(&text, "Pss"))
            .unwrap_or(0);
        process.cpu_ticks = read(entry.path().join("stat"))
            .and_then(|stat| stat_ticks(&stat))
            .unwrap_or(0);
        found.entry(role).or_default().add(&process);
    }
    found
}

/// What a sandbox costs over a window, and the host beside it. The parts of a sandbox are the
/// growth since before the burst, over the places that held one.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Cost {
    /// What the leaves are charged for each sandbox: the density.
    pub leaf_mib: f64,
    /// What the host gave for each, the stock's change taken out.
    pub host_mib: f64,
    pub anon_mib: f64,
    pub file_mib: f64,
    pub shmem_mib: f64,
    pub kernel_mib: f64,
    pub sec_pagetables_mib: f64,
    pub pagetables_mib: f64,
    pub slab_unreclaimable_mib: f64,
    pub percpu_mib: f64,
    pub cpu_millicores: f64,
    /// The host's own kernel memory, inside cgroups and outside.
    pub host_kernel_stack_mib: f64,
    pub host_slab_unreclaimable_mib: f64,
    pub vmm_threads: f64,
    pub vmm_descriptors: f64,
    pub vmm_rss_mib: f64,
    pub vmm_pte_mib: f64,
    pub busy_cpus: f64,
    pub guest_cpus: f64,
    /// The CPUs of the host that KVM kept looking for work of vCPUs that had none.
    pub halt_poll_cpus: Option<f64>,
    pub available_percent: Option<f64>,
    pub node_pss_mib: f64,
    /// The node's own processes by what they are.
    pub node: BTreeMap<String, NodeCost>,
    pub sharing: Option<Sharing>,
}

/// What one kind of the node's own processes holds and spends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct NodeCost {
    pub processes: u64,
    pub pss_mib: f64,
    pub rss_mib: f64,
    pub threads: u64,
    pub cpus: f64,
}

/// The mean over the VMMs that were looked at closely.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Sharing {
    pub vmms: usize,
    pub rss_mib: f64,
    pub pss_mib: f64,
    pub pss_anon_mib: f64,
    pub pss_file_mib: f64,
    pub private_mib: f64,
    /// The large files that the VMMs map, and those of them that only one maps. Guests of one
    /// template that never paused map the same ones: a file alone is a page cache of its own.
    pub files: usize,
    pub files_alone: usize,
    /// What a VMM's leaf is charged beside its guest's memory and the page cache.
    pub beside_guest_p50_mib: f64,
    pub beside_guest_p99_mib: f64,
    pub beside_guest_most_mib: f64,
    /// The time of a VMM's threads over the window by what they do, in thousandths of a CPU: over
    /// the VMMs that were looked at at both of its ends.
    pub thread_millicores: BTreeMap<String, f64>,
}

fn hundredth(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn tenth(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

/// The mean of what the VMMs of `end` show, their threads' time since `start`.
fn sharing(start: &HostSample, end: &HostSample) -> Option<Sharing> {
    let count = end.closely.len();
    if count == 0 {
        return None;
    }
    let mean = |field: fn(&Close) -> u64| {
        let sum: u64 = end.closely.values().map(field).sum();
        tenth(sum as f64 / 1024.0 / count as f64)
    };
    let mut ticks: BTreeMap<String, u64> = BTreeMap::new();
    let mut both = 0u32;
    for (pid, after) in &end.closely {
        let Some(before) = start.closely.get(pid) else {
            continue;
        };
        both += 1;
        for (class, spent) in &after.threads {
            let had = before.threads.get(class).copied().unwrap_or(0);
            *ticks.entry(class.clone()).or_default() += spent.saturating_sub(had);
        }
    }
    let mut files: BTreeMap<&str, usize> = BTreeMap::new();
    for file in end.closely.values().flat_map(|close| &close.files) {
        *files.entry(file).or_default() += 1;
    }
    let mut beside: Vec<u64> = (end.closely.values())
        .map(|close| close.beside_guest_kib)
        .collect();
    beside.sort_unstable();
    let beside_at = |permille: usize| {
        let rank = (beside.len() * permille).div_ceil(1_000).max(1) - 1;
        tenth(beside.get(rank).copied().unwrap_or(0) as f64 / 1024.0)
    };
    let (cpu, before) = (&end.vitals.cpu, &start.vitals.cpu);
    Some(Sharing {
        vmms: count,
        rss_mib: mean(|close| close.rss_kib),
        pss_mib: mean(|close| close.pss_kib),
        pss_anon_mib: mean(|close| close.pss_anon_kib),
        pss_file_mib: mean(|close| close.pss_file_kib),
        private_mib: mean(|close| close.private_kib),
        files: files.len(),
        files_alone: files.values().filter(|vmms| **vmms == 1).count(),
        beside_guest_p50_mib: beside_at(500),
        beside_guest_p99_mib: beside_at(990),
        beside_guest_most_mib: beside_at(1_000),
        thread_millicores: ticks
            .into_iter()
            .map(|(class, ticks)| {
                let cpus = cpu.cpus_of(before, ticks) / f64::from(both.max(1));
                (class, hundredth(cpus * 1000.0))
            })
            .collect(),
    })
}

impl Cost {
    /// What a sandbox cost at `end`, the end of a window that began at `start` and took `seconds`,
    /// where `held` sandboxes ran on a host that was at `baseline` before them.
    pub fn of(
        baseline: &HostSample,
        start: &HostSample,
        end: &HostSample,
        held: f64,
        seconds: f64,
    ) -> Self {
        let each = |after: u64, before: u64| {
            if held > 0.0 {
                tenth((after as f64 - before as f64) / MIB / held)
            } else {
                0.0
            }
        };
        let (_, leaves, parts) = end.guests();
        let (_, leaves_before, parts_before) = baseline.guests();
        // What the stock grew by is no guest's; what it shrank by was given to nobody.
        let available = |sample: &HostSample| sample.vitals.memory("MemAvailable");
        let host = available(baseline) as f64
            - available(end) as f64
            - (end.stock().1 as f64 - baseline.stock().1 as f64);
        let grown = |name: &str| each(end.vitals.memory(name), baseline.vitals.memory(name));
        let stock_us: u64 = (end.leaves.iter())
            .filter(|(_, leaf)| leaf.stock)
            .map(|(name, leaf)| {
                let had = start.leaves.get(name).map_or(0, |before| before.cpu_us);
                leaf.cpu_us.saturating_sub(had)
            })
            .sum();
        let guests_us = (end.vms_cpu_us)
            .saturating_sub(start.vms_cpu_us)
            .saturating_sub(stock_us);
        let vmms = end.vmms.count.max(1) as f64;
        let node: BTreeMap<String, NodeCost> = (end.node.iter())
            .map(|(role, process)| {
                let had = start.node.get(role).map_or(0, |before| before.cpu_ticks);
                let spent = process.cpu_ticks.saturating_sub(had);
                let cost = NodeCost {
                    processes: process.count,
                    pss_mib: tenth(process.pss_kib as f64 / 1024.0),
                    rss_mib: tenth(process.rss_kib as f64 / 1024.0),
                    threads: process.threads,
                    cpus: hundredth(end.vitals.cpu.cpus_of(&start.vitals.cpu, spent)),
                };
                (role.clone(), cost)
            })
            .collect();
        let cpus = end.vitals.cpu.since(&start.vitals.cpu);
        Cost {
            leaf_mib: each(leaves, leaves_before),
            host_mib: if held > 0.0 {
                tenth(host / MIB / held)
            } else {
                0.0
            },
            anon_mib: each(parts.anon, parts_before.anon),
            file_mib: each(parts.file, parts_before.file),
            shmem_mib: each(parts.shmem, parts_before.shmem),
            kernel_mib: each(parts.kernel, parts_before.kernel),
            sec_pagetables_mib: each(parts.sec_pagetables, parts_before.sec_pagetables),
            pagetables_mib: each(parts.pagetables, parts_before.pagetables),
            slab_unreclaimable_mib: each(parts.slab_unreclaimable, parts_before.slab_unreclaimable),
            percpu_mib: each(parts.percpu, parts_before.percpu),
            cpu_millicores: if held > 0.0 && seconds > 0.0 {
                hundredth(guests_us as f64 / 1e3 / seconds / held)
            } else {
                0.0
            },
            host_kernel_stack_mib: grown("KernelStack"),
            host_slab_unreclaimable_mib: grown("SUnreclaim"),
            vmm_threads: tenth(end.vmms.threads as f64 / vmms),
            vmm_descriptors: tenth(end.vmms.descriptors as f64 / vmms),
            vmm_rss_mib: tenth(end.vmms.rss_kib as f64 / 1024.0 / vmms),
            vmm_pte_mib: tenth(end.vmms.pte_kib as f64 / 1024.0 / vmms),
            busy_cpus: cpus.busy,
            guest_cpus: cpus.guest,
            halt_poll_cpus: (start.vitals.halt_poll_ns.zip(end.vitals.halt_poll_ns))
                .filter(|_| seconds > 0.0)
                .map(|(from, to)| hundredth(to.saturating_sub(from) as f64 / 1e9 / seconds)),
            available_percent: end.vitals.available_percent().map(tenth),
            node_pss_mib: tenth(node.values().map(|cost| cost.pss_mib).sum()),
            node,
            sharing: sharing(start, end),
        }
    }
}

#[cfg(test)]
#[path = "sample.test.rs"]
mod tests;
