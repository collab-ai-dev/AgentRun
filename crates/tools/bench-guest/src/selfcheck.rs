//! The guest self-check's writer: values written with direct I/O to a disk file and to anonymous
//! memory, each acknowledged by a line once its write returns, and scans of both on request.
//!
//! Each unit of 4096 bytes holds one value repeated: its writer in the top 16 bits and the
//! writer's sequence in the low 48. A unit whose words differ is torn. The writer:
//!
//! 1. fills every disk unit, then every memory unit, printing `<writer> <unit> <sequence>` after
//!    each write;
//! 2. prints `R`;
//! 3. until `<dir>/stop` exists: scans when `<dir>/dump.<n>` appears (writing `<dir>/scan.<n>`,
//!    one little-endian u64 per unit, disk first, and printing `D <n>`), then writes one random
//!    disk unit and one random memory unit and sleeps its pace.

use std::io::Write as _;
use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use snafu::ResultExt as _;

use crate::error::{ArgumentsSnafu, IoSnafu, Result};

/// The bytes of one unit, and the alignment of a direct read or write.
pub const UNIT: usize = 4096;
/// The writer of disk units.
pub const DISK_WRITER: u64 = 1;
/// The writer of memory units.
pub const MEMORY_WRITER: u64 = 3;
/// What a scan holds for a unit whose words differ.
pub const TORN: u64 = u64::MAX;
/// Units a disk scan reads at once.
const SCAN_UNITS: usize = 256;

/// The value writer `writer` writes at its sequence `sequence`.
pub fn value(writer: u64, sequence: u64) -> u64 {
    (writer << 48) | (sequence & ((1 << 48) - 1))
}

/// Fills `unit` with `value`, little-endian, word after word.
pub fn fill(unit: &mut [u8], value: u64) {
    for word in unit.chunks_exact_mut(8) {
        word.copy_from_slice(&value.to_le_bytes());
    }
}

/// The value `unit` holds, or [`TORN`] when its words differ.
pub fn held(unit: &[u8]) -> u64 {
    let mut words = unit
        .chunks_exact(8)
        .map(|word| u64::from_le_bytes(word.try_into().unwrap_or([0xff; 8])));
    let Some(first) = words.next() else {
        return TORN;
    };
    if words.all(|word| word == first) {
        first
    } else {
        TORN
    }
}

/// A buffer whose start is aligned to [`UNIT`], as direct I/O asks.
pub struct Aligned {
    bytes: Vec<u8>,
    start: usize,
    len: usize,
}

impl Aligned {
    /// A zeroed buffer of `len` bytes.
    pub fn new(len: usize) -> Aligned {
        let bytes = vec![0u8; len + UNIT];
        let misaligned = bytes.as_ptr() as usize % UNIT;
        let start = if misaligned == 0 {
            0
        } else {
            UNIT - misaligned
        };
        Aligned { bytes, start, len }
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.bytes[self.start..self.start + self.len]
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.bytes[self.start..self.start + self.len]
    }
}

/// A xorshift64* picker of units.
pub struct Picker(u64);

impl Picker {
    pub fn new(seed: u64) -> Picker {
        Picker(if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        })
    }

    /// The next number.
    pub fn draw(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// A number below `bound`, which is above zero.
    pub fn below(&mut self, bound: usize) -> usize {
        (self.draw() % bound.max(1) as u64) as usize
    }
}

/// What a writer writes and where.
#[derive(Clone, Debug)]
pub struct Plan {
    /// Where its stop, dump and scan files are.
    pub dir: PathBuf,
    /// Its disk file.
    pub disk: PathBuf,
    pub disk_units: usize,
    pub memory_units: usize,
    /// The sleep after each pair of random writes.
    pub pace: Duration,
}

/// Opens the disk file for direct I/O, `units` units long.
#[cfg(target_os = "linux")]
pub(crate) fn open_disk(path: &Path, units: usize) -> Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(rustix::fs::OFlags::DIRECT.bits() as i32)
        .open(path)
        .context(IoSnafu {
            what: "opening the disk file for direct I/O",
        })?;
    file.set_len((units * UNIT) as u64).context(IoSnafu {
        what: "sizing the disk file",
    })?;
    Ok(file)
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn open_disk(path: &Path, _units: usize) -> Result<std::fs::File> {
    ArgumentsSnafu {
        reason: format!(
            "{}: the writer's direct I/O runs on Linux only",
            path.display()
        ),
    }
    .fail()
}

struct Writer<'a, F> {
    plan: &'a Plan,
    disk: std::fs::File,
    memory: Vec<u8>,
    buffer: Aligned,
    disk_sequence: u64,
    memory_sequence: u64,
    dumps: u64,
    out: F,
}

impl<F: FnMut(&str) -> Result<()>> Writer<'_, F> {
    fn write_disk(&mut self, unit: usize) -> Result<()> {
        let sequence = self.disk_sequence;
        fill(self.buffer.as_mut_slice(), value(DISK_WRITER, sequence));
        self.disk
            .write_all_at(self.buffer.as_slice(), (unit * UNIT) as u64)
            .context(IoSnafu {
                what: "writing a disk unit",
            })?;
        self.disk_sequence += 1;
        (self.out)(&format!("{DISK_WRITER} {unit} {sequence}"))
    }

    fn write_memory(&mut self, unit: usize) -> Result<()> {
        let sequence = self.memory_sequence;
        fill(
            &mut self.memory[unit * UNIT..(unit + 1) * UNIT],
            value(MEMORY_WRITER, sequence),
        );
        self.memory_sequence += 1;
        (self.out)(&format!("{MEMORY_WRITER} {unit} {sequence}"))
    }

    /// Scans both when the next dump is asked for.
    fn dump_if_asked(&mut self) -> Result<()> {
        let next = self.dumps + 1;
        if !self.plan.dir.join(format!("dump.{next}")).exists() {
            return Ok(());
        }
        let units = self.plan.disk_units + self.plan.memory_units;
        let mut scan = Vec::with_capacity(units * 8);
        let mut read = Aligned::new(SCAN_UNITS * UNIT);
        let mut at = 0;
        while at < self.plan.disk_units {
            let count = SCAN_UNITS.min(self.plan.disk_units - at);
            let bytes = &mut read.as_mut_slice()[..count * UNIT];
            self.disk
                .read_exact_at(bytes, (at * UNIT) as u64)
                .context(IoSnafu {
                    what: "reading the disk file back",
                })?;
            for unit in bytes.chunks_exact(UNIT) {
                scan.extend_from_slice(&held(unit).to_le_bytes());
            }
            at += count;
        }
        for unit in self.memory.chunks_exact(UNIT) {
            scan.extend_from_slice(&held(unit).to_le_bytes());
        }
        let partial = self.plan.dir.join(format!(".scan.{next}"));
        let mut file = std::fs::File::create(&partial).context(IoSnafu {
            what: "creating a scan",
        })?;
        file.write_all(&scan).context(IoSnafu {
            what: "writing a scan",
        })?;
        drop(file);
        std::fs::rename(&partial, self.plan.dir.join(format!("scan.{next}"))).context(IoSnafu {
            what: "publishing a scan",
        })?;
        self.dumps = next;
        (self.out)(&format!("D {next}"))
    }
}

/// Runs the writer of `plan`, each line through `out`, until its stop file exists.
pub fn run(plan: &Plan, out: impl FnMut(&str) -> Result<()>) -> Result<()> {
    if plan.disk_units == 0 || plan.memory_units == 0 {
        return ArgumentsSnafu {
            reason: "the writer writes at least one disk unit and one memory unit",
        }
        .fail();
    }
    let disk = open_disk(&plan.disk, plan.disk_units)?;
    let mut writer = Writer {
        plan,
        disk,
        memory: vec![0u8; plan.memory_units * UNIT],
        buffer: Aligned::new(UNIT),
        disk_sequence: 1,
        memory_sequence: 1,
        dumps: 0,
        out,
    };
    for unit in 0..plan.disk_units {
        writer.write_disk(unit)?;
    }
    for unit in 0..plan.memory_units {
        writer.write_memory(unit)?;
    }
    (writer.out)("R")?;
    let mut picker = Picker::new(0x9e37_79b9_7f4a_7c15 ^ u64::from(std::process::id()));
    let stop = plan.dir.join("stop");
    loop {
        writer.dump_if_asked()?;
        if stop.exists() {
            return Ok(());
        }
        let unit = picker.below(plan.disk_units);
        writer.write_disk(unit)?;
        let unit = picker.below(plan.memory_units);
        writer.write_memory(unit)?;
        std::thread::sleep(plan.pace);
    }
}

#[cfg(test)]
#[path = "selfcheck.test.rs"]
mod tests;
