//! The memory run table: which piece of a restored memory file maps from which layer, and which
//! is private anonymous zero. What no run covers maps the base.
//!
//! ```text
//! 0..8    magic `ARRUN001`     8..12   layers     12..16  count
//! 16..24  file_size            24..28  crc        28..32  reserved
//! then `count` entries of 32 bytes, in order of their first byte:
//! 0..8    first    8..16  length    16..20  source    20..24  reserved    24..32  offset
//! ```
//!
//! The CRC32C covers the whole table, header and entries, with its own field read as zero.

use snafu::ensure;

use crate::codec::{array, check_len, check_magic, check_zero, crc_without, put, u32_at, u64_at};
use crate::error::{ChecksumSnafu, Format, LengthSnafu, OverlapSnafu, Result, ValueSnafu};

/// The magic of a run table.
pub const RUN_MAGIC: [u8; 8] = *b"ARRUN001";
/// The most runs a table holds.
pub const MAX_RUNS: u32 = 1 << 20;
/// The source of a zero run: private anonymous memory.
pub const ZERO_SOURCE: u32 = u32::MAX;
/// The alignment of every run's first byte, length and offset.
pub const RUN_ALIGN: u64 = 4096;

const FORMAT: Format = Format::RunTable;
const HEADER_LEN: usize = 32;
const ENTRY_LEN: usize = 32;
const CRC_AT: usize = 24;

/// What a run maps from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RunSource {
    /// The k-th layer descriptor the node lends, k in 1..=`layers`, newest first.
    Layer(u32),
    /// Private anonymous zero.
    Zero,
}

impl RunSource {
    const fn as_u32(self) -> u32 {
        match self {
            RunSource::Layer(k) => k,
            RunSource::Zero => ZERO_SOURCE,
        }
    }
}

/// One run of the memory file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Run {
    /// The first byte of the memory file the run covers.
    pub first: u64,
    /// The run's length in bytes, not zero.
    pub length: u64,
    /// What the run maps from.
    pub source: RunSource,
    /// The byte of the source's descriptor the run's first byte maps from; zero for a zero run.
    pub offset: u64,
}

impl Run {
    /// The byte after the run's last.
    pub const fn end(&self) -> u64 {
        self.first.saturating_add(self.length)
    }
}

/// A memory run table.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RunTable {
    /// The number of layer descriptors lent after the table's own.
    pub layers: u32,
    /// The size of the memory file.
    pub file_size: u64,
    /// The runs, in order of their first byte, none overlapping.
    pub runs: Vec<Run>,
}

impl RunTable {
    /// Decodes and validates a table of exactly its header and its entries.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        check_len(FORMAT, "header", bytes.len(), HEADER_LEN)?;
        check_magic(FORMAT, array(bytes, 0), &RUN_MAGIC, 3)?;
        let layers = u32_at(bytes, 8);
        let count = u32_at(bytes, 12);
        let file_size = u64_at(bytes, 16);
        check_count(count)?;
        // At most 2^20 entries of 32 bytes.
        let len = HEADER_LEN + ENTRY_LEN * count as usize;
        ensure!(
            bytes.len() == len,
            LengthSnafu {
                format: FORMAT,
                field: "count",
                expected: len as u64,
                actual: bytes.len() as u64,
            }
        );
        let stored = u32_at(bytes, CRC_AT);
        let computed = crc_without(bytes, CRC_AT);
        ensure!(
            stored == computed,
            ChecksumSnafu {
                format: FORMAT,
                field: "crc",
                stored,
                computed,
            }
        );
        check_zero(FORMAT, "reserved", &bytes[28..HEADER_LEN], 28)?;
        let mut runs = Vec::with_capacity(count as usize);
        for (i, entry) in bytes[HEADER_LEN..].chunks_exact(ENTRY_LEN).enumerate() {
            let base = (HEADER_LEN + i * ENTRY_LEN) as u64;
            check_zero(FORMAT, "reserved", &entry[20..24], base + 20)?;
            let source = match u32_at(entry, 16) {
                ZERO_SOURCE => RunSource::Zero,
                k => RunSource::Layer(k),
            };
            runs.push(Run {
                first: u64_at(entry, 0),
                length: u64_at(entry, 8),
                source,
                offset: u64_at(entry, 24),
            });
        }
        let table = RunTable {
            layers,
            file_size,
            runs,
        };
        table.validate()?;
        Ok(table)
    }

    /// Checks every rule a table keeps, as [`RunTable::decode`] does: at most `MAX_RUNS` runs,
    /// each aligned to 4096, not empty, in order and not overlapping, within the file, from a
    /// lent layer or zero, and a zero run at offset zero.
    pub fn validate(&self) -> Result<()> {
        let count = u32::try_from(self.runs.len()).unwrap_or(u32::MAX);
        check_count(count)?;
        let mut end = 0u64;
        for (i, run) in self.runs.iter().enumerate() {
            let i = i as u64;
            for (field, value) in [
                ("first", run.first),
                ("length", run.length),
                ("offset", run.offset),
            ] {
                ensure!(
                    value.is_multiple_of(RUN_ALIGN),
                    ValueSnafu {
                        format: FORMAT,
                        field: "alignment",
                        value,
                        reason: match field {
                            "first" => "a run's first byte is not a multiple of 4096",
                            "length" => "a run's length is not a multiple of 4096",
                            _ => "a run's offset is not a multiple of 4096",
                        },
                    }
                );
            }
            ensure!(
                run.length != 0,
                ValueSnafu {
                    format: FORMAT,
                    field: "alignment",
                    value: i,
                    reason: "a run is empty",
                }
            );
            ensure!(
                run.first >= end,
                OverlapSnafu {
                    format: FORMAT,
                    index: i,
                    first: run.first,
                    end,
                }
            );
            let run_end = run.first.checked_add(run.length);
            ensure!(
                run_end.is_some_and(|e| e <= self.file_size),
                ValueSnafu {
                    format: FORMAT,
                    field: "bounds",
                    value: i,
                    reason: "a run ends past the memory file",
                }
            );
            ensure!(
                run.offset.checked_add(run.length).is_some(),
                ValueSnafu {
                    format: FORMAT,
                    field: "offset",
                    value: i,
                    reason: "a run's source range ends past the largest offset",
                }
            );
            match run.source {
                RunSource::Layer(k) => ensure!(
                    k != ZERO_SOURCE && (1..=self.layers).contains(&k),
                    ValueSnafu {
                        format: FORMAT,
                        field: "source",
                        value: u64::from(k),
                        reason: "a run names no lent layer",
                    }
                ),
                RunSource::Zero => ensure!(
                    run.offset == 0,
                    ValueSnafu {
                        format: FORMAT,
                        field: "zero_offset",
                        value: run.offset,
                        reason: "a zero run has a non-zero offset",
                    }
                ),
            }
            end = run.end();
        }
        Ok(())
    }

    /// The table's bytes, after [`RunTable::validate`].
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut out = vec![0u8; HEADER_LEN + ENTRY_LEN * self.runs.len()];
        put(&mut out, 0, &RUN_MAGIC);
        put(&mut out, 8, &self.layers.to_le_bytes());
        // At most `MAX_RUNS` after `validate`.
        put(&mut out, 12, &(self.runs.len() as u32).to_le_bytes());
        put(&mut out, 16, &self.file_size.to_le_bytes());
        for (run, entry) in self
            .runs
            .iter()
            .zip(out[HEADER_LEN..].chunks_exact_mut(ENTRY_LEN))
        {
            put(entry, 0, &run.first.to_le_bytes());
            put(entry, 8, &run.length.to_le_bytes());
            put(entry, 16, &run.source.as_u32().to_le_bytes());
            put(entry, 24, &run.offset.to_le_bytes());
        }
        let crc = crc_without(&out, CRC_AT);
        put(&mut out, CRC_AT, &crc.to_le_bytes());
        Ok(out)
    }

    /// The run that covers byte `at` of the memory file; `None` where the base maps it.
    pub fn run_at(&self, at: u64) -> Option<&Run> {
        let i = self.runs.partition_point(|run| run.first <= at);
        let run = self.runs.get(i.checked_sub(1)?)?;
        (at < run.end()).then_some(run)
    }
}

fn check_count(count: u32) -> Result<()> {
    ensure!(
        count <= MAX_RUNS,
        ValueSnafu {
            format: FORMAT,
            field: "count",
            value: u64::from(count),
            reason: "the table holds more than 1,048,576 runs",
        }
    );
    Ok(())
}

#[cfg(test)]
#[path = "run_table.test.rs"]
mod tests;
