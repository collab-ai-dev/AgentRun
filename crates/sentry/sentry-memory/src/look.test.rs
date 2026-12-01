use super::*;

const EVENTS: &[u8] = b"low 0\nhigh 7\nmax 3\noom 2\noom_kill 1\noom_group_kill 0\n";

#[test]
fn a_look_reads_the_kernels_keys_and_ignores_the_rest() {
    let stat = b"anon 1000\nfile 2000\nkernel 300\nkernel_stack 10\npagetables 20\npercpu 5\nsock 9\nshmem 400\nslab_reclaimable 100\nslab_unreclaimable 50\nworkingset_refault_file 77\npgmajfault 12\nunknown_key 99\n";
    let look = MemoryLook::parse(EVENTS, stat).unwrap();
    assert_eq!(
        look,
        MemoryLook {
            anon: 1000,
            file: 2000,
            shmem: 400,
            kernel: Some(300),
            slab_reclaimable: 100,
            kernel_parts: 85,
            file_refaults: 77,
            major_faults: 12,
            high_events: 7,
            max_events: 3,
            oom_events: 2,
            oom_kills: 1,
        }
    );
}

#[test]
fn held_memory_takes_the_kernel_total_less_reclaimable_slab() {
    let look = MemoryLook {
        anon: 1000,
        shmem: 400,
        kernel: Some(300),
        slab_reclaimable: 100,
        kernel_parts: 85,
        ..MemoryLook::default()
    };
    assert_eq!(look.held(), HeldMemory(1000 + 400 + 200));
}

#[test]
fn a_kernel_with_no_total_sums_the_parts() {
    let stat = b"anon 10\nshmem 1\nslab_unreclaimable 3\nkernel_stack 4\npagetables 5\npercpu 6\nslab_reclaimable 1000\n";
    let look = MemoryLook::parse(b"", stat).unwrap();
    assert_eq!(look.kernel, None);
    assert_eq!(look.kernel_parts, 18);
    assert_eq!(look.held(), HeldMemory(10 + 1 + 18));
}

#[test]
fn reclaimable_slab_is_not_held_memory() {
    let only_slab = MemoryLook {
        kernel: Some(4096),
        slab_reclaimable: 4096,
        ..MemoryLook::default()
    };
    assert_eq!(only_slab.held(), HeldMemory(0));
    let more_slab_than_total = MemoryLook {
        kernel: Some(10),
        slab_reclaimable: 4096,
        ..MemoryLook::default()
    };
    assert_eq!(more_slab_than_total.held(), HeldMemory(0));
}

#[test]
fn the_parts_win_where_they_exceed_the_total_less_slab() {
    let look = MemoryLook {
        kernel: Some(100),
        slab_reclaimable: 90,
        kernel_parts: 40,
        ..MemoryLook::default()
    };
    assert_eq!(look.held(), HeldMemory(40));
}

#[test]
fn a_number_is_digits_only() {
    for bad in [
        &b"anon -1\n"[..],
        b"anon 1.5\n",
        b"anon 0x10\n",
        b"anon \n",
        b"anon  1\n",
    ] {
        assert!(
            matches!(
                MemoryLook::parse(b"", bad),
                Err(Error::Number { key: "anon", .. })
            ),
            "{:?}",
            String::from_utf8_lossy(bad)
        );
    }
    assert!(matches!(
        MemoryLook::parse(b"max +1\n", b""),
        Err(Error::Number { key: "max", .. })
    ));
}

#[test]
fn a_number_past_a_u64_is_refused() {
    assert!(MemoryLook::parse(b"", b"anon 18446744073709551615\n").is_ok());
    assert!(matches!(
        MemoryLook::parse(b"", b"anon 18446744073709551616\n"),
        Err(Error::Number { .. })
    ));
}

#[test]
fn a_line_without_a_value_is_skipped_and_missing_keys_read_zero() {
    let look = MemoryLook::parse(b"populated\n\n", b"anon\nfile 5").unwrap();
    assert_eq!(look.anon, 0);
    assert_eq!(look.file, 5);
    assert_eq!(look.max_events, 0);
}
