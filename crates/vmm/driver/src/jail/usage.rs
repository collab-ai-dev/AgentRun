//! What a VMM's cgroup leaf says that its VM uses.
//!
//! | File | Read for |
//! |---|---|
//! | `cpu.stat` | `usage_usec`, the CPU time |
//! | `memory.current` | The memory now |
//! | `memory.peak` | The most memory there was; Linux 5.19 |
//! | `io.stat` | `rbytes` and `wbytes` of every device; there only with the `io` controller |
//! | `memory.stat` | `sec_pagetables`, a guest's shadow page tables; read on a PVM host only |
//! | `memory.max` | The limit those tables count against; read on a PVM host only |
//!
//! The first two are of every leaf: without them there is no reading. A file that the host does
//! not have leaves its part out, which is not the same as zero.

use std::io;
use std::path::Path;

use crate::driver::{ShadowPages, VmIo, VmUsage};

/// Reads the leaf at `leaf`. The files are read when it is called, on the caller's thread.
pub fn read_usage(leaf: &Path) -> io::Result<VmUsage> {
    usage_of(|name| std::fs::read_to_string(leaf.join(name)))
}

fn usage_of(read: impl Fn(&str) -> io::Result<String>) -> io::Result<VmUsage> {
    let malformed = || io::Error::from(io::ErrorKind::InvalidData);
    let optional = |name| match read(name) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        answer => answer.map(Some),
    };
    let cpu_usec = stat_value(&read("cpu.stat")?, "usage_usec").ok_or_else(malformed)?;
    let memory_bytes = bytes(&read("memory.current")?).ok_or_else(malformed)?;
    let memory_peak_bytes = match optional("memory.peak")? {
        Some(text) => Some(bytes(&text).ok_or_else(malformed)?),
        None => None,
    };
    let io = match optional("io.stat")? {
        Some(text) => Some(io_total(&text).ok_or_else(malformed)?),
        None => None,
    };
    Ok(VmUsage {
        cpu_usec,
        memory_bytes,
        memory_peak_bytes,
        io,
        shadow_pages: None,
    })
}

/// Reads what the shadow page tables of the leaf's guest take, on a host that has them.
pub fn read_shadow_pages(leaf: &Path) -> io::Result<ShadowPages> {
    let read = |name| std::fs::read_to_string(leaf.join(name));
    let malformed = || io::Error::from(io::ErrorKind::InvalidData);
    let limit = read("memory.max")?;
    Ok(ShadowPages {
        bytes: stat_value(&read("memory.stat")?, "sec_pagetables").ok_or_else(malformed)?,
        limit_bytes: match limit.trim() {
            "max" => None,
            limit => Some(bytes(limit).ok_or_else(malformed)?),
        },
    })
}

/// The value of `key` in a file of one `key value` a line.
pub fn stat_value(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let (name, value) = line.split_once(' ')?;
        (name == key).then(|| value.trim().parse().ok()).flatten()
    })
}

fn bytes(text: &str) -> Option<u64> {
    text.trim().parse().ok()
}

/// The bytes of every device of an `io.stat`, each a line of `major:minor key=value …`. A device
/// with no I/O of the leaf has no line, or one without keys.
fn io_total(text: &str) -> Option<VmIo> {
    let mut total = VmIo::default();
    for field in text
        .lines()
        .flat_map(|line| line.split_whitespace().skip(1))
    {
        let sum = match field.split_once('=') {
            Some(("rbytes", value)) => (&mut total.read_bytes, value),
            Some(("wbytes", value)) => (&mut total.write_bytes, value),
            _ => continue,
        };
        *sum.0 = sum.0.saturating_add(sum.1.parse().ok()?);
    }
    Some(total)
}

#[cfg(test)]
#[path = "usage.test.rs"]
mod tests;
