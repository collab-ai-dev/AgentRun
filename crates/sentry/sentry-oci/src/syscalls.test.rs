use super::*;

#[test]
fn the_table_holds_383_distinct_calls_sorted_by_name() {
    assert_eq!(CALLS.len(), 383);
    assert!(CALLS.windows(2).all(|w| w[0].0 < w[1].0));
    let mut numbers: Vec<u32> = CALLS.iter().map(|(_, n)| *n).collect();
    numbers.sort_unstable();
    numbers.dedup();
    assert_eq!(numbers.len(), 383);
}

#[test]
fn known_numbers() {
    assert_eq!(number("read"), Some(0));
    assert_eq!(number("clone"), Some(56));
    assert_eq!(number("mkdir"), Some(83));
    assert_eq!(number("mkdirat"), Some(258));
    assert_eq!(number("newfstatat"), Some(262));
    assert_eq!(number("rseq"), Some(334));
    assert_eq!(number("pidfd_send_signal"), Some(424));
    assert_eq!(number("clone3"), Some(435));
    assert_eq!(number("openat2"), Some(437));
    assert_eq!(number("mseal"), Some(462));
    assert_eq!(number("file_setattr"), Some(469));
}

#[test]
fn names_x86_64_lacks_are_none() {
    for name in [
        "_llseek",
        "fstatat64",
        "arm_fadvise64_64",
        "socketcall",
        "nope",
    ] {
        assert_eq!(number(name), None, "{name}");
    }
}
