use super::*;

#[test]
fn a_field_of_memory_is_read_by_its_whole_name() {
    let meminfo =
        "PageTables:        52012 kB\nSecPageTables:     20812 kB\nHugePages_Total:       0\n";
    assert_eq!(kib(meminfo, "SecPageTables"), Some(20_812));
    assert_eq!(kib(meminfo, "PageTables"), Some(52_012));
    assert_eq!(kib(meminfo, "Pages"), None);
    let smaps = "55d0-7ffc ---p 00000000 00:00 0    [rollup]\nRss:              182044 kB\nPss:              176531 kB\nPss_Dirty:        170000 kB\nPrivate_Dirty:    169124 kB\n";
    assert_eq!(kib(smaps, "Pss"), Some(176_531));
    assert_eq!(kib(smaps, "Private_Dirty"), Some(169_124));
}

#[test]
fn faults_are_counted_from_the_end_of_the_command_s_name() {
    let stat = "4242 (fc (v) 1 2 3) S 1 4242 4242 0 -1 4194560 8123 7 55 9 10 11 0 0 20 0 5";
    assert_eq!(faults_of(stat), Some((8_123, 55)));
    assert_eq!(faults_of("4242 (fc) S 1"), None);
    assert_eq!(faults_of("nothing"), None);
}

#[test]
fn a_group_says_its_page_tables_and_all_of_the_kernel_s_part() {
    let stat = "anon 1\nfile 2\nkernel 50331648\nkernel_stack 16384\npagetables 8192\nsec_pagetables 21311488\n";
    assert_eq!(
        group_of(stat),
        Some(Group {
            sec_pagetables: 21_311_488,
            kernel: 50_331_648,
        })
    );
    assert_eq!(group_of("kernel 1\n"), None);
}

#[test]
fn what_kvm_counted_during_a_workload_is_a_difference() {
    let before = ShadowCounters {
        mmu_shadow_zapped: 10,
        mmu_recycled: 1,
        pages_4k: 900,
    };
    let after = ShadowCounters {
        mmu_shadow_zapped: 4_010,
        mmu_recycled: 1,
        pages_4k: 700,
    };
    assert_eq!(
        after.since(before),
        ShadowCounters {
            mmu_shadow_zapped: 4_000,
            mmu_recycled: 0,
            pages_4k: 700,
        }
    );
}
