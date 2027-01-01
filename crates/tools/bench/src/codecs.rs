//! The `Codecs, CRC` bench: CRC32C and LZ4 block throughput over buffers of several sizes.

use std::hint::black_box;

use crate::case::{BenchCase, CaseOutcome, Timing, time_cell};
use crate::population::Population;
use crate::report::CellResult;

/// The bench's name in the catalog.
const NAME: &str = "Codecs, CRC";

/// The CRC32C (Castagnoli) of the nine ASCII digits `123456789`.
const CRC32C_CHECK: u32 = 0xE306_9283;

/// CRC32C and LZ4 block compress and decompress, each over every buffer size. It runs as a flow
/// check: its figures decide nothing yet.
#[derive(Debug)]
pub(crate) struct CodecsCrc {
    sizes: Vec<usize>,
}

impl CodecsCrc {
    pub(crate) fn new(sizes: Vec<usize>) -> Self {
        Self { sizes }
    }
}

impl BenchCase for CodecsCrc {
    fn name(&self) -> &'static str {
        NAME
    }

    fn id(&self) -> &'static str {
        "codecs-crc"
    }

    fn flow_check(&self) -> bool {
        true
    }

    fn run(&self, population: &Population, outcome: &mut CaseOutcome) {
        outcome
            .facts
            .insert("cpu_crc32c_instructions", crc_instructions().to_owned());
        outcome
            .facts
            .insert("host_requirement", "one pinned core".to_owned());
        outcome.facts.insert("pinned_core", "none".to_owned());
        let check = agentrun_artifact_format::crc32c(b"123456789");
        if check != CRC32C_CHECK {
            outcome.fail(
                NAME,
                None,
                "the CRC32C of the check string is wrong",
                format!("expected {CRC32C_CHECK:#010x}, computed {check:#010x}"),
            );
        }
        for &size in &self.sizes {
            run_size(population, size, outcome);
        }
    }
}

fn run_size(population: &Population, size: usize, outcome: &mut CaseOutcome) {
    let input = sample_data(size);
    let size_text = size_label(size);

    let label = format!("crc32c {size_text}");
    let timing = time_cell(population, size, || {
        black_box(agentrun_artifact_format::crc32c(black_box(&input)));
    });
    record(outcome, label, "crc32c", size, timing, None);

    let label = format!("crc32c by instruction {size_text}");
    let timing = time_cell(population, size, || {
        black_box(crc32c::crc32c(black_box(&input)));
    });
    record(outcome, label, "crc32c-instruction", size, timing, None);

    let label = format!("lz4 compress {size_text}");
    let mut compressed = vec![0u8; lz4_flex::block::get_maximum_output_size(size)];
    let compressed_len = match lz4_flex::block::compress_into(&input, &mut compressed) {
        Ok(len) => len,
        Err(error) => {
            outcome.fail(
                NAME,
                Some(label),
                "LZ4 refused to compress",
                error.to_string(),
            );
            return;
        }
    };
    let ratio = compressed_len as f64 / size as f64;
    let timing = time_cell(population, size, || {
        let _ = black_box(lz4_flex::block::compress_into(
            black_box(&input),
            &mut compressed,
        ));
    });
    record(outcome, label, "lz4 compress", size, timing, Some(ratio));

    let label = format!("lz4 decompress {size_text}");
    let packed = compressed
        .get(..compressed_len)
        .unwrap_or_default()
        .to_vec();
    let mut output = vec![0u8; size];
    match lz4_flex::block::decompress_into(&packed, &mut output) {
        Ok(len) if len == size && output == input => {}
        Ok(len) => {
            outcome.fail(
                NAME,
                Some(label),
                "LZ4 did not give back the bytes it compressed",
                format!("{len} bytes back of {size}"),
            );
            return;
        }
        Err(error) => {
            outcome.fail(
                NAME,
                Some(label),
                "LZ4 refused to decompress",
                error.to_string(),
            );
            return;
        }
    }
    let timing = time_cell(population, size, || {
        let _ = black_box(lz4_flex::block::decompress_into(
            black_box(&packed),
            &mut output,
        ));
    });
    record(outcome, label, "lz4 decompress", size, timing, Some(ratio));
}

fn record(
    outcome: &mut CaseOutcome,
    label: String,
    operation: &'static str,
    bytes: usize,
    timing: Option<Timing>,
    ratio: Option<f64>,
) {
    let Some(timing) = timing else {
        outcome.fail(NAME, Some(label), "the cell took no sample", "");
        return;
    };
    let p50 = timing.nanos_per_op.p50;
    let mib_per_sec = if p50 > 0.0 {
        bytes as f64 / (p50 / 1e9) / f64::from(1u32 << 20)
    } else {
        0.0
    };
    outcome.cells.push(CellResult {
        label,
        operation,
        bytes,
        iterations_per_sample: timing.iterations,
        nanos_per_op: timing.nanos_per_op,
        mib_per_sec_p50: mib_per_sec,
        ratio,
    });
}

/// The CPU's CRC32C instructions, where the host has them.
fn crc_instructions() -> &'static str {
    #[cfg(target_arch = "x86_64")]
    {
        if std::is_x86_feature_detected!("avx512f") && std::is_x86_feature_detected!("vpclmulqdq") {
            return "avx512 vpclmulqdq";
        }
        if std::is_x86_feature_detected!("pclmulqdq") {
            return "pclmulqdq";
        }
        if std::is_x86_feature_detected!("sse4.2") {
            return "sse4.2";
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        if std::arch::is_aarch64_feature_detected!("pmull") {
            return "armv8 pmull";
        }
        if std::arch::is_aarch64_feature_detected!("crc") {
            return "armv8 crc";
        }
    }
    "none"
}

/// A size in its largest whole binary unit: `4 KiB`, `1 MiB`, or bytes.
pub(crate) fn size_label(size: usize) -> String {
    if size >= 1 << 20 && size.is_multiple_of(1 << 20) {
        format!("{} MiB", size >> 20)
    } else if size >= 1 << 10 && size.is_multiple_of(1 << 10) {
        format!("{} KiB", size >> 10)
    } else {
        format!("{size} B")
    }
}

/// Deterministic data that compresses part way: words of text, with a run of 64 random bytes in
/// about one draw of sixteen, so about two fifths of the bytes are random.
pub(crate) fn sample_data(size: usize) -> Vec<u8> {
    const WORDS: [&[u8]; 8] = [
        b"sandbox ",
        b"restore ",
        b"memory ",
        b"page ",
        b"node ",
        b"layer ",
        b"checkpoint ",
        b"guest ",
    ];
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut out = Vec::with_capacity(size + 64);
    while out.len() < size {
        let draw = next();
        if draw.is_multiple_of(16) {
            for _ in 0..8 {
                out.extend_from_slice(&next().to_le_bytes());
            }
        } else {
            let word = WORDS[usize::try_from(draw >> 8).unwrap_or(0) % WORDS.len()];
            out.extend_from_slice(word);
        }
    }
    out.truncate(size);
    out
}

#[cfg(test)]
#[path = "codecs.test.rs"]
mod tests;
