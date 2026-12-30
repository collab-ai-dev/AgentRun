use super::{crc32c, crc32c_append, crc32c_raw};

/// The polynomial by its definition, a bit at a time.
fn by_bits(seed: u32, data: &[u8]) -> u32 {
    let mut state = seed;
    for &byte in data {
        state ^= u32::from(byte);
        for _ in 0..8 {
            state = if state & 1 != 0 {
                (state >> 1) ^ 0x82f6_3b78
            } else {
                state >> 1
            };
        }
    }
    state
}

/// The next value of a small generator: the same values in every run.
fn next(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

fn bytes(state: &mut u64, len: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity(len + 8);
    while data.len() < len {
        data.extend_from_slice(&next(state).to_le_bytes());
    }
    data.truncate(len);
    data
}

#[test]
fn the_raw_form_is_the_uncomplemented_state() {
    let data: Vec<u8> = (0..1000u32).map(|i| (i * 31 + 7) as u8).collect();
    for seed in [0, 100_007, 0xffff_ffff] {
        // Every length around the widths that a kernel folds.
        for len in (0..=300).chain([511, 512, 513, 1000]) {
            let data = &data[..len];
            assert_eq!(crc32c_raw(seed, data), by_bits(seed, data), "{seed} {len}");
        }
    }
    assert_eq!(crc32c(b"123456789"), 0xe306_9283);
    assert_eq!(!crc32c_raw(!0, b"123456789"), 0xe306_9283);
    assert_eq!(crc32c(b""), 0);
}

#[test]
fn every_length_seed_and_alignment_has_the_values_of_another_implementation() {
    let state = &mut 0x9e37_79b9_7f4a_7c15;
    let data = bytes(state, (1 << 20) + 64);
    for round in 0..2_000 {
        // Small lengths most often: a kernel changes its way there.
        let most = [64, 1 << 10, 1 << 14, 1 << 20][round % 4];
        let len = (next(state) % (most + 1)) as usize;
        let from = (next(state) % 64) as usize;
        let seed = next(state) as u32;
        let data = &data[from..from + len];
        let told = (round, len, from, seed);
        assert_eq!(crc32c(data), ::crc32c::crc32c(data), "{told:?}");
        assert_eq!(
            crc32c_raw(seed, data),
            !::crc32c::crc32c_append(!seed, data),
            "{told:?}"
        );
        let cut = (next(state) % (len as u64 + 1)) as usize;
        assert_eq!(
            crc32c_append(crc32c(&data[..cut]), &data[cut..]),
            crc32c(data),
            "{told:?} {cut}"
        );
    }
}
