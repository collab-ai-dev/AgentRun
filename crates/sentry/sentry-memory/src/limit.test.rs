use super::*;

#[test]
fn max_is_no_limit() {
    assert_eq!(parse_limit(b"max\n").unwrap(), None);
    assert_eq!(parse_limit(b"max").unwrap(), None);
}

#[test]
fn a_limit_is_decimal_bytes() {
    assert_eq!(parse_limit(b"536870912\n").unwrap(), Some(536_870_912));
    assert_eq!(parse_limit(b"0").unwrap(), Some(0));
    for bad in [&b""[..], b"\n", b"MAX", b"12k", b" 12", b"-1", b"max\n\n"] {
        assert!(
            parse_limit(bad).is_err(),
            "{:?}",
            String::from_utf8_lossy(bad)
        );
    }
}

#[test]
fn the_margin_is_a_sixty_fourth_capped_at_16_mib() {
    assert_eq!(margin(64 << 20), 1 << 20);
    assert_eq!(margin(1 << 30), 16 << 20);
    assert_eq!(margin(4 << 30), 16 << 20);
    assert_eq!(margin(63), 0);
}

#[test]
fn the_wall_is_held_memory_plus_the_margin_at_the_limit() {
    let wall = Wall::of(64 << 20);
    assert_eq!(wall.margin, 1 << 20);
    assert!(wall.reached_by(HeldMemory(63 << 20)));
    assert!(!wall.reached_by(HeldMemory((63 << 20) - 1)));
    assert!(Wall::of(10).reached_by(HeldMemory(u64::MAX)));
}

#[test]
fn the_soft_limit_is_the_hard_one_less_a_sixteenth() {
    assert_eq!(MemorySoftLimit::below(1600).0, 1500);
    assert_eq!(MemorySoftLimit::below(512 << 20).0, 480 << 20);
    assert_eq!(MemorySoftLimit::below(15).0, 15);
    assert_eq!(MemorySoftLimit::below(0).0, 0);
}
