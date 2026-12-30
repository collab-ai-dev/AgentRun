use super::{CodecsCrc, sample_data, size_label};
use crate::case::{BenchCase, CaseOutcome};
use crate::population::Population;

#[test]
fn sizes_are_labelled_in_binary_units() {
    assert_eq!(size_label(4096), "4 KiB");
    assert_eq!(size_label(1 << 20), "1 MiB");
    assert_eq!(size_label(1536), "1536 B");
    assert_eq!(size_label(100), "100 B");
}

#[test]
fn the_sample_data_is_deterministic_and_compresses_part_way() {
    let data = sample_data(65536);
    assert_eq!(data.len(), 65536);
    assert_eq!(data, sample_data(65536));
    let compressed = lz4_flex::block::compress(&data);
    let ratio = compressed.len() as f64 / data.len() as f64;
    assert!(ratio > 0.2 && ratio < 0.9, "ratio {ratio}");
    assert_eq!(sample_data(3).len(), 3);
}

#[test]
fn a_tiny_population_runs_every_cell() {
    let case = CodecsCrc::new(vec![4096, 65536]);
    let mut outcome = CaseOutcome::default();
    case.run(
        &Population {
            samples: 2,
            warmup: 0,
        },
        &mut outcome,
    );
    assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
    let labels: Vec<_> = outcome.cells.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(
        labels,
        vec![
            "crc32c 4 KiB",
            "crc32c by instruction 4 KiB",
            "lz4 compress 4 KiB",
            "lz4 decompress 4 KiB",
            "crc32c 64 KiB",
            "crc32c by instruction 64 KiB",
            "lz4 compress 64 KiB",
            "lz4 decompress 64 KiB",
        ]
    );
    for cell in &outcome.cells {
        assert!(cell.nanos_per_op.p50 > 0.0, "{cell:?}");
        assert!(cell.mib_per_sec_p50 > 0.0, "{cell:?}");
        assert_eq!(cell.ratio.is_some(), !cell.operation.starts_with("crc32c"));
    }
    assert!(outcome.facts.contains_key("cpu_crc32c_instructions"));
}
