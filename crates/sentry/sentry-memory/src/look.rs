//! One look at a memory cgroup: the keys of `memory.events` and `memory.stat` the rules read.

use snafu::ensure;

use crate::error::{Error, NumberSnafu};

/// One reading of a memory cgroup, taken from `memory.events` first and `memory.stat` after.
/// Every value of `memory.stat` is in bytes; a key the kernel does not name reads 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryLook {
    /// `anon`.
    pub anon: u64,
    /// `file`: the page cache, which reclaim can drop.
    pub file: u64,
    /// `shmem`.
    pub shmem: u64,
    /// `kernel`, where the kernel names a total.
    pub kernel: Option<u64>,
    /// `slab_reclaimable`.
    pub slab_reclaimable: u64,
    /// `slab_unreclaimable + kernel_stack + pagetables + percpu`, for a kernel with no total.
    pub kernel_parts: u64,
    /// `workingset_refault_file`: file pages faulted back in after reclaim took them.
    pub file_refaults: u64,
    /// `pgmajfault`; recorded only.
    pub major_faults: u64,
    /// `high` of `memory.events`.
    pub high_events: u64,
    /// `max` of `memory.events`.
    pub max_events: u64,
    /// `oom` of `memory.events`.
    pub oom_events: u64,
    /// `oom_kill` of `memory.events`.
    pub oom_kills: u64,
}

/// Memory the kernel cannot reclaim without ending a process (a guest has no swap): `anon +
/// shmem + max(kernel - slab_reclaimable, kernel_parts)`, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct HeldMemory(pub u64);

impl MemoryLook {
    /// Parses a reading: `events` is the text of `memory.events`, `stat` that of `memory.stat`.
    /// Lines are `key value`; a value is decimal digits only; unknown keys are ignored.
    pub fn parse(events: &[u8], stat: &[u8]) -> Result<MemoryLook, Error> {
        let mut look = MemoryLook::default();
        for (key, value) in pairs(events) {
            match key {
                b"high" => look.high_events = number("high", value)?,
                b"max" => look.max_events = number("max", value)?,
                b"oom" => look.oom_events = number("oom", value)?,
                b"oom_kill" => look.oom_kills = number("oom_kill", value)?,
                _ => {}
            }
        }
        let mut kernel_parts = 0u64;
        for (key, value) in pairs(stat) {
            match key {
                b"anon" => look.anon = number("anon", value)?,
                b"file" => look.file = number("file", value)?,
                b"shmem" => look.shmem = number("shmem", value)?,
                b"kernel" => look.kernel = Some(number("kernel", value)?),
                b"slab_reclaimable" => {
                    look.slab_reclaimable = number("slab_reclaimable", value)?;
                }
                b"slab_unreclaimable" => {
                    kernel_parts =
                        kernel_parts.saturating_add(number("slab_unreclaimable", value)?);
                }
                b"kernel_stack" => {
                    kernel_parts = kernel_parts.saturating_add(number("kernel_stack", value)?);
                }
                b"pagetables" => {
                    kernel_parts = kernel_parts.saturating_add(number("pagetables", value)?);
                }
                b"percpu" => kernel_parts = kernel_parts.saturating_add(number("percpu", value)?),
                b"workingset_refault_file" => {
                    look.file_refaults = number("workingset_refault_file", value)?;
                }
                b"pgmajfault" => look.major_faults = number("pgmajfault", value)?,
                _ => {}
            }
        }
        look.kernel_parts = kernel_parts;
        Ok(look)
    }

    /// The memory reclaim cannot drop.
    pub fn held(&self) -> HeldMemory {
        let kernel = self
            .kernel
            .map_or(0, |total| total.saturating_sub(self.slab_reclaimable))
            .max(self.kernel_parts);
        HeldMemory(self.anon.saturating_add(self.shmem).saturating_add(kernel))
    }
}

/// The `key value` pairs of a cgroup file. A line without a space has no value and is skipped.
fn pairs(text: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    text.split(|b| *b == b'\n').filter_map(|line| {
        let space = line.iter().position(|b| *b == b' ')?;
        let (key, rest) = line.split_at(space);
        Some((key, rest.get(1..).unwrap_or_default()))
    })
}

/// A value of decimal digits only, at most a `u64`.
pub(crate) fn number(key: &'static str, value: &[u8]) -> Result<u64, Error> {
    ensure!(
        !value.is_empty() && value.iter().all(u8::is_ascii_digit),
        NumberSnafu { key }
    );
    let mut total = 0u64;
    for digit in value {
        total = match total
            .checked_mul(10)
            .and_then(|n| n.checked_add(u64::from(digit - b'0')))
        {
            Some(n) => n,
            None => return NumberSnafu { key }.fail(),
        };
    }
    Ok(total)
}

#[cfg(test)]
#[path = "look.test.rs"]
mod tests;
