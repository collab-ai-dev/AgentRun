//! How busy the host's CPUs are: a sampler reads the kernel's tick counts once a second, and the
//! node states the share of them that ran something, averaged over ten seconds.
//!
//! A host that sells more vCPUs than it has CPUs slows its guests long before any of them waits
//! for a CPU: two busy threads of one core share it. Neither a run queue nor a pressure file tells
//! that, so the share of the busy CPUs is read itself.

use std::time::{Duration, Instant};

/// The time over which a share counts: a burst shorter than it moves the average little.
const AVERAGE_OVER: Duration = Duration::from_secs(10);

const PPM: i64 = 1_000_000;

/// The tick counts of all the host's CPUs since its boot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTicks {
    /// Ticks in which a CPU ran something. A guest's are among them once.
    pub busy: u64,
    /// Every tick: a CPU that waits for a disk is idle.
    pub all: u64,
    /// The logical CPUs that are on.
    pub cpus: u32,
}

/// The counts of a `/proc/stat` text.
pub fn parse_cpu_ticks(text: &str) -> Option<CpuTicks> {
    let mut lines = text.lines();
    let sum = lines.next()?.strip_prefix("cpu ")?;
    let mut counts = [0u64; 8];
    let mut read = 0;
    // user nice system idle iowait irq softirq steal, then guest and guest_nice, which are in
    // user and nice already.
    for (count, field) in counts.iter_mut().zip(sum.split_ascii_whitespace()) {
        *count = field.parse().ok()?;
        read += 1;
    }
    if read < counts.len() {
        return None;
    }
    let [user, nice, system, idle, wait, irq, soft_irq, steal] = counts;
    let add = |of: &[u64]| {
        of.iter()
            .fold(0u64, |sum, count| sum.saturating_add(*count))
    };
    let busy = add(&[user, nice, system, irq, soft_irq, steal]);
    let cpus = lines.take_while(|line| line.starts_with("cpu")).count();
    Some(CpuTicks {
        busy,
        all: add(&[busy, idle, wait]),
        cpus: u32::try_from(cpus).ok().filter(|cpus| *cpus > 0)?,
    })
}

/// How busy the host's CPUs are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostCpu {
    /// The logical CPUs that are on.
    pub cpus: u32,
    /// The share of them that ran something, in parts per million.
    pub busy_ppm: u32,
    /// The threads of a core.
    pub threads_per_core: u32,
}

/// The average share of the busy CPUs.
#[derive(Debug, Default)]
pub struct CpuAverage {
    last: Option<(CpuTicks, Instant)>,
    busy_ppm: Option<i64>,
}

impl CpuAverage {
    /// Takes the counts read at `now`. Answers the average share in parts per million, from the
    /// second reading on.
    pub fn observe(&mut self, ticks: CpuTicks, now: Instant) -> Option<u32> {
        let (before, at) = self.last.replace((ticks, now))?;
        let all = ticks.all.saturating_sub(before.all);
        // A CPU that went off takes its counts along: the next reading counts from here.
        let busy = ticks.busy.saturating_sub(before.busy).min(all);
        if all > 0 {
            let share = u128::from(busy) * u128::from(PPM.unsigned_abs()) / u128::from(all);
            let share = i64::try_from(share).unwrap_or(PPM);
            let millis = |time: Duration| i64::try_from(time.as_millis()).unwrap_or(i64::MAX / PPM);
            let passed = millis(now.saturating_duration_since(at)).min(3_600_000);
            self.busy_ppm = Some(self.busy_ppm.map_or(share, |average| {
                average + (share - average) * passed / (passed + millis(AVERAGE_OVER))
            }));
        }
        self.busy_ppm
            .and_then(|share| u32::try_from(share.clamp(0, PPM)).ok())
    }
}

/// Reads the host's CPUs into `average`; none before its second reading, and where the kernel
/// tells no counts.
pub fn read_host_cpu(average: &mut CpuAverage) -> Option<HostCpu> {
    let ticks = parse_cpu_ticks(&std::fs::read_to_string("/proc/stat").ok()?)?;
    let busy_ppm = average.observe(ticks, Instant::now())?;
    // A kernel or a machine with no such file runs one thread a core.
    let is_shared = std::fs::read_to_string("/sys/devices/system/cpu/smt/active")
        .is_ok_and(|active| active.trim() == "1");
    Some(HostCpu {
        cpus: ticks.cpus,
        busy_ppm,
        threads_per_core: if is_shared { 2 } else { 1 },
    })
}

#[cfg(test)]
#[path = "host_cpu.test.rs"]
mod tests;
