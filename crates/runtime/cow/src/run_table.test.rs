use super::*;
use crate::error::FormatError;

const FILE: u64 = 64 << 20;

/// A table's bytes as given, with a valid CRC and no other check.
fn raw(layers: u32, file_size: u64, runs: &[(u64, u64, u32, u64)]) -> Vec<u8> {
    let mut out = vec![0u8; HEADER_LEN + ENTRY_LEN * runs.len()];
    put(&mut out, 0, &RUN_MAGIC);
    put(&mut out, 8, &layers.to_le_bytes());
    put(&mut out, 12, &(runs.len() as u32).to_le_bytes());
    put(&mut out, 16, &file_size.to_le_bytes());
    for (i, (first, length, source, offset)) in runs.iter().enumerate() {
        let at = HEADER_LEN + ENTRY_LEN * i;
        put(&mut out, at, &first.to_le_bytes());
        put(&mut out, at + 8, &length.to_le_bytes());
        put(&mut out, at + 16, &source.to_le_bytes());
        put(&mut out, at + 24, &offset.to_le_bytes());
    }
    recrc(&mut out);
    out
}

fn recrc(bytes: &mut [u8]) {
    let crc = crc_without(bytes, CRC_AT);
    put(bytes, CRC_AT, &crc.to_le_bytes());
}

fn refused(layers: u32, runs: &[(u64, u64, u32, u64)]) -> &'static str {
    RunTable::decode(&raw(layers, FILE, runs))
        .unwrap_err()
        .refused()
}

fn sample() -> RunTable {
    RunTable {
        layers: 2,
        file_size: FILE,
        runs: vec![
            Run {
                first: 0,
                length: 4096,
                source: RunSource::Layer(1),
                offset: 0,
            },
            Run {
                first: 8192,
                length: 16384,
                source: RunSource::Zero,
                offset: 0,
            },
            Run {
                first: 1 << 20,
                length: 1 << 20,
                source: RunSource::Layer(2),
                offset: 4096,
            },
        ],
    }
}

#[test]
fn a_table_round_trips_and_answers_which_run_covers_a_byte() {
    let table = sample();
    let bytes = table.encode().unwrap();
    assert_eq!(bytes.len(), 32 + 3 * 32);
    assert_eq!(RunTable::decode(&bytes).unwrap(), table);
    assert_eq!(table.run_at(0), Some(&table.runs[0]));
    assert_eq!(table.run_at(4095), Some(&table.runs[0]));
    assert_eq!(table.run_at(4096), None, "the base maps a gap");
    assert_eq!(table.run_at(8192 + 16383), Some(&table.runs[1]));
    assert_eq!(table.run_at(2 << 20), None);
    let empty = RunTable {
        layers: 0,
        file_size: FILE,
        runs: Vec::new(),
    };
    assert_eq!(RunTable::decode(&empty.encode().unwrap()).unwrap(), empty);
    assert_eq!(empty.run_at(0), None);
}

#[test]
fn a_bad_magic_a_newer_version_or_a_short_table_is_refused() {
    let mut bytes = sample().encode().unwrap();
    bytes[..8].copy_from_slice(b"ARRUN002");
    assert!(matches!(
        RunTable::decode(&bytes),
        Err(FormatError::Version { .. })
    ));
    bytes[..8].copy_from_slice(b"ARCOW001");
    assert!(matches!(
        RunTable::decode(&bytes),
        Err(FormatError::Magic { .. })
    ));
    assert_eq!(RunTable::decode(&[0; 31]).unwrap_err().refused(), "header");
}

#[test]
fn a_count_that_does_not_match_the_length_or_passes_the_cap_is_refused() {
    let bytes = sample().encode().unwrap();
    assert_eq!(
        RunTable::decode(&bytes[..bytes.len() - 32])
            .unwrap_err()
            .refused(),
        "count"
    );
    let mut longer = bytes.clone();
    longer.extend_from_slice(&[0; 32]);
    assert_eq!(RunTable::decode(&longer).unwrap_err().refused(), "count");
    let mut over = raw(1, FILE, &[]);
    put(&mut over, 12, &(MAX_RUNS + 1).to_le_bytes());
    recrc(&mut over);
    assert_eq!(RunTable::decode(&over).unwrap_err().refused(), "count");
}

#[test]
fn a_crc_mismatch_is_refused() {
    let mut bytes = sample().encode().unwrap();
    bytes[40] ^= 0x10;
    assert_eq!(RunTable::decode(&bytes).unwrap_err().refused(), "crc");
}

#[test]
fn every_first_length_and_offset_is_a_multiple_of_4096() {
    assert_eq!(refused(1, &[(512, 4096, 1, 0)]), "alignment");
    assert_eq!(refused(1, &[(0, 4097, 1, 0)]), "alignment");
    assert_eq!(refused(1, &[(0, 4096, 1, 100)]), "alignment");
    assert_eq!(refused(1, &[(0, 0, 1, 0)]), "alignment");
}

#[test]
fn overlapping_runs_or_runs_out_of_order_are_refused() {
    assert_eq!(
        refused(1, &[(0, 8192, 1, 0), (4096, 4096, 1, 0)]),
        "overlap"
    );
    assert_eq!(
        refused(1, &[(8192, 4096, 1, 0), (0, 4096, 1, 0)]),
        "overlap"
    );
    // Adjacent runs do not overlap.
    RunTable::decode(&raw(1, FILE, &[(0, 4096, 1, 0), (4096, 4096, 1, 0)])).unwrap();
}

#[test]
fn a_run_ends_within_the_file() {
    assert_eq!(refused(1, &[(FILE - 4096, 8192, 1, 0)]), "bounds");
    assert_eq!(refused(1, &[(u64::MAX - 4095, 4096 * 2, 1, 0)]), "bounds");
    RunTable::decode(&raw(1, FILE, &[(FILE - 4096, 4096, 1, 0)])).unwrap();
}

#[test]
fn a_run_names_a_lent_layer_or_zero_and_a_zero_run_has_no_offset() {
    assert_eq!(refused(2, &[(0, 4096, 0, 0)]), "source");
    assert_eq!(refused(2, &[(0, 4096, 3, 0)]), "source");
    assert_eq!(refused(2, &[(0, 4096, ZERO_SOURCE, 4096)]), "zero_offset");
    let mut table = sample();
    table.layers = u32::MAX;
    table.runs[0].source = RunSource::Layer(ZERO_SOURCE);
    assert_eq!(table.encode().unwrap_err().refused(), "source");
}

#[test]
fn a_reserved_byte_that_is_not_zero_is_refused() {
    let mut bytes = raw(1, FILE, &[(0, 4096, 1, 0)]);
    bytes[30] = 1;
    recrc(&mut bytes);
    assert_eq!(RunTable::decode(&bytes).unwrap_err().refused(), "reserved");
    let mut bytes = raw(1, FILE, &[(0, 4096, 1, 0)]);
    bytes[32 + 21] = 1;
    recrc(&mut bytes);
    assert_eq!(RunTable::decode(&bytes).unwrap_err().refused(), "reserved");
}

#[test]
fn the_encoder_refuses_what_the_decoder_refuses() {
    let mut table = sample();
    table.runs.swap(0, 1);
    assert_eq!(table.encode().unwrap_err().refused(), "overlap");
    let mut table = sample();
    table.runs[2].length = FILE;
    assert_eq!(table.encode().unwrap_err().refused(), "bounds");
}

#[test]
fn a_run_whose_source_range_overflows_is_refused() {
    let offset = u64::MAX - 4095;
    assert_eq!(refused(1, &[(0, 8192, 1, offset)]), "offset");
}
