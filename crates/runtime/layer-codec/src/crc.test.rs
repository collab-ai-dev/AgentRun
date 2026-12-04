use super::crc32c_raw;

fn table_raw(seed: u32, data: &[u8]) -> u32 {
    let mut c = seed;
    for &x in data {
        c ^= u32::from(x);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                (c >> 1) ^ 0x82f6_3b78
            } else {
                c >> 1
            };
        }
    }
    c
}

#[test]
fn the_raw_form_is_the_uncomplemented_state() {
    let data: Vec<u8> = (0..1000u32).map(|i| (i * 31 + 7) as u8).collect();
    for seed in [0, 100_007, 0xffff_ffff] {
        assert_eq!(crc32c_raw(seed, &data), table_raw(seed, &data));
    }
    assert_eq!(!crc32c_raw(!0, b"123456789"), 0xe306_9283);
    assert_eq!(crc32c::crc32c(b"123456789"), 0xe306_9283);
}
