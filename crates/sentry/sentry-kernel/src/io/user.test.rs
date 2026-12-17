use super::*;
use crate::testhost::io::{io_world, poke};

#[test]
fn a_range_past_user_space_faults_even_with_no_bytes() {
    assert_eq!(check_range(USER_TOP, 0), Ok(()));
    assert_eq!(check_range(USER_TOP + 1, 0), Err(Errno::EFAULT));
    assert_eq!(check_range(USER_TOP - 4, 5), Err(Errno::EFAULT));
    assert_eq!(check_range(u64::MAX, 2), Err(Errno::EFAULT));
    assert_eq!(check_range(0x1000, u64::MAX >> 1), Err(Errno::EFAULT));
}

#[test]
fn the_total_cuts_the_vector_that_crosses_it_and_empties_the_later_ones() {
    let (_world, ctx) = io_world();
    let at = 0x9000;
    let mut b = Vec::new();
    for (base, len) in [
        (0x1_0000u64, MAX_RW_COUNT - 10),
        (0x2_0000, 100),
        (0x3_0000, 5),
    ] {
        b.extend_from_slice(&base.to_ne_bytes());
        b.extend_from_slice(&len.to_ne_bytes());
    }
    poke(&ctx, at, &b);
    let v = read_vectors(&ctx, at, 3).unwrap();
    assert_eq!(v.total, MAX_RW_COUNT);
    assert_eq!(
        *v.ranges,
        [(0x1_0000, MAX_RW_COUNT - 10), (0x2_0000, 10), (0x3_0000, 0)]
    );
    assert_eq!(read_vectors(&ctx, at, 0).unwrap(), Vectors::default());
}

#[test]
fn a_window_skips_what_is_done_and_empty_vectors() {
    let v = Vectors {
        ranges: vec![(100, 4), (200, 0), (300, 6)].into(),
        total: 10,
    };
    assert_eq!(v.window(0, 100, 64), [(100, 4), (300, 6)]);
    assert_eq!(v.window(5, 100, 64), [(301, 5)]);
    assert_eq!(v.window(0, 5, 64), [(100, 4), (300, 1)]);
    assert_eq!(v.window(0, 100, 1), [(100, 4)]);
}

#[test]
fn a_string_reads_to_its_nul_within_its_bound() {
    let (_world, ctx) = io_world();
    poke(&ctx, 0x5000 - 3, b"abcdef\0");
    assert_eq!(read_string(&ctx, 0x5000 - 3, 10).unwrap(), b"abcdef");
    assert_eq!(read_string(&ctx, 0x5000 - 3, 5), Err(Errno::ENAMETOOLONG));
}
