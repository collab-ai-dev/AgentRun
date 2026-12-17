use super::*;

#[test]
fn a_request_takes_its_ranges_in_order_from_the_stack_up_to_a_few_and_from_the_heap_beyond() {
    for n in [0usize, 1, 4, 5, 9] {
        let ranges: Vec<(u64, u64)> = (0..n as u64).map(|i| (0x1000 * (i + 1), i + 7)).collect();
        let seen = with_iovecs(&ranges, |list| {
            list.iter().map(|v| (v.addr, v.length)).collect::<Vec<_>>()
        });
        assert_eq!(seen, ranges, "{n} ranges");
    }
    // A few ranges are described on the stack: the list lies beside a local of the caller's
    // frame; more lie on the heap.
    let local = 0u8;
    let near = |p: *const Iovec| (p as usize).abs_diff(&raw const local as usize) < 64 * 1024;
    assert!(with_iovecs(&[(1, 1); FEW_IOVECS], |list| near(
        list.as_ptr()
    )));
    assert!(!with_iovecs(&[(1, 1); FEW_IOVECS + 1], |list| near(
        list.as_ptr()
    )));
}

#[test]
fn what_each_served_call_writes_or_reads_shares_no_cache_line_with_another_object() {
    for (name, align, size) in [
        (
            "ThreadPage",
            align_of::<ThreadPage>(),
            size_of::<ThreadPage>(),
        ),
        ("Record", align_of::<Record>(), size_of::<Record>()),
        (
            "LinuxSpace",
            align_of::<LinuxSpace>(),
            size_of::<LinuxSpace>(),
        ),
    ] {
        assert_eq!(align, 128, "{name}");
        assert!(size.is_multiple_of(128), "{name}: {size}");
    }
}
