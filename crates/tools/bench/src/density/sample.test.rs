use agentrun_identity::BackendKind;

use super::*;

const STAT: &str = "cpu  100 20 30 400 50 6 7 0 80 4\n\
                    cpu0 50 10 15 200 25 3 4 0 40 2\n\
                    cpu1 50 10 15 200 25 3 3 0 40 2\n\
                    intr 1\n";

#[test]
fn a_guests_time_is_counted_once_and_a_wait_for_a_disk_is_idle() {
    let times = CpuTimes::parse(STAT).unwrap();
    assert_eq!(
        times,
        CpuTimes {
            cpus: 2,
            busy: 163,
            guest: 84,
            system: 43,
            idle: 450,
        }
    );
    let later = CpuTimes {
        busy: times.busy + 100,
        guest: times.guest + 50,
        idle: times.idle + 100,
        ..times
    };
    let used = later.since(&times);
    assert_eq!((used.busy, used.guest, used.idle), (1.0, 0.5, 1.0));
    assert_eq!(times.since(&times), CpuUse::default());
    assert_eq!(CpuTimes::parse("cpu  1 2\n"), None);
}

#[test]
fn a_process_name_with_spaces_and_parentheses_does_not_shift_its_times() {
    let stat = "42 (a (b) c) S 1 42 42 0 -1 4194560 10 0 0 0 31 11 0 0 20 0 8 0 9 1 2";
    assert_eq!(stat_ticks(stat), Some(42));
    assert_eq!(stat_ticks("42 (a"), None);
}

#[test]
fn a_node_process_has_the_role_its_command_line_names() {
    let config = Path::new("/srv/node-a/agentrund.toml");
    let role = |argv: &[&str]| role_of(argv, config);
    assert_eq!(
        role(&["/opt/agentrund", "--config", "/srv/node-a/agentrund.toml"]),
        Some("control".to_owned())
    );
    assert_eq!(
        role(&["agentrund", "remote", "--config=/srv/node-a/agentrund.toml"]),
        Some("remote".to_owned())
    );
    assert_eq!(
        role(&[
            "agentrund",
            "egress",
            "--settings",
            "/srv/node-a/system/egress/3.json"
        ]),
        Some("egress".to_owned())
    );
    assert_eq!(
        role(&["agentrund", "--config", "/srv/node-b/agentrund.toml"]),
        None
    );
    assert_eq!(
        role(&["firecracker", "--config", "/srv/node-a/agentrund.toml"]),
        None
    );
}

#[test]
fn a_kind_of_memory_stat_is_read_from_its_own_line() {
    let stat = "anon_thp 7\nanon 100\nfile 60\nshmem 20\nkernel 50\nkernel_stack 1\n\
                pagetables 5\nsec_pagetables 9\nslab_unreclaimable 3\npercpu 2\n";
    let parts = memory_parts(stat);
    assert_eq!((parts.anon, parts.file, parts.shmem), (100, 60, 20));
    assert_eq!((parts.kernel, parts.sec_pagetables), (50, 9));
    assert_eq!((parts.pagetables, parts.percpu), (5, 2));
    // An older kernel names no total.
    assert_eq!(memory_parts("kernel_stack 1\nslab 4\nsock 2\n").kernel, 7);
}

#[test]
fn memory_is_read_by_its_names() {
    let read = meminfo_of("MemTotal: 1000 kB\nMemAvailable:  400 kB\nHugetlb: 3 kB\n");
    assert_eq!(read.len(), 2);
    let vitals = Vitals {
        meminfo_kib: read,
        ..Vitals::default()
    };
    assert_eq!(vitals.available_percent(), Some(40.0));
    assert_eq!(Vitals::default().available_percent(), None);
}

#[test]
fn a_vmm_is_read_from_its_status_and_its_rollup() {
    let process = Process::of_status(
        "Name:\tfirecracker\nVmRSS:\t  900 kB\nRssAnon:\t 100 kB\nRssFile:\t 700 kB\n\
         RssShmem:\t 100 kB\nVmPTE:\t 40 kB\nThreads:\t6\n",
    );
    assert_eq!(
        (process.rss_kib, process.pte_kib, process.threads),
        (900, 40, 6)
    );
    let close = Close::of_rollup(
        "Rss: 900 kB\nPss: 300 kB\nPss_Anon: 100 kB\nPss_File: 200 kB\nPrivate_Clean: 10 kB\n\
         Private_Dirty: 90 kB\n",
    );
    assert_eq!((close.pss_kib, close.private_kib), (300, 100));
}

#[test]
fn a_few_of_many_are_spread_over_them() {
    let all: Vec<u32> = (0..1_000).collect();
    let few = spread_over(&all, 4);
    assert_eq!(few, [0, 250, 500, 750]);
    assert_eq!(spread_over(&all[..3], 64), [0, 1, 2]);
    assert!(spread_over(&all, 0).is_empty());
}

fn leaf(mib: u64, anon: u64, cpu_us: u64, stock: bool) -> Leaf {
    Leaf {
        current: mib << 20,
        parts: MemoryParts {
            anon: anon << 20,
            ..MemoryParts::default()
        },
        cpu_us,
        stock,
    }
}

fn host(available_mib: u64, leaves: &[(&str, Leaf)], vms_cpu_us: u64) -> HostSample {
    HostSample {
        vitals: Vitals {
            meminfo_kib: BTreeMap::from([
                ("MemTotal".to_owned(), 100_000 << 10),
                ("MemAvailable".to_owned(), available_mib << 10),
            ]),
            ..Vitals::default()
        },
        leaves: (leaves.iter())
            .map(|(name, leaf)| ((*name).to_owned(), *leaf))
            .collect(),
        vms_cpu_us,
        ..HostSample::default()
    }
}

#[test]
fn the_cost_of_a_guest_is_what_each_part_grew_by_for_each_sandbox() {
    let before = host(50_000, &[("s1", leaf(10, 5, 0, true))], 0);
    // Two guests, and one more empty VMM that the stock made in the window.
    let leaves = [
        ("g1", leaf(150, 100, 0, false)),
        ("g2", leaf(90, 60, 0, false)),
        ("s1", leaf(10, 5, 0, true)),
        ("s2", leaf(10, 5, 0, true)),
    ];
    let after = host(49_690, &leaves, 0);
    let cost = Cost::of(&before, &before, &after, 2.0, 60.0);
    assert_eq!((cost.leaf_mib, cost.anon_mib), (120.0, 80.0));
    // The 10 MiB of the new stock are no guest's.
    assert_eq!(cost.host_mib, 150.0);
    assert_eq!(cost.available_percent, Some(49.7));
}

#[test]
fn the_time_of_a_leaf_that_ended_in_the_window_is_in_it() {
    let before = host(
        1,
        &[
            ("g1", leaf(1, 1, 1_000_000, false)),
            ("s1", leaf(1, 1, 200_000, true)),
        ],
        1_200_000,
    );
    // The first guest ended after three more seconds, one that took its place ran for a second,
    // and the stock spent a half.
    let after = host(
        1,
        &[
            ("g2", leaf(1, 1, 1_000_000, false)),
            ("s1", leaf(1, 1, 700_000, true)),
        ],
        1_200_000 + 3_000_000 + 1_000_000 + 500_000,
    );
    let mut before = before;
    let cost = Cost::of(&before, &before, &after, 1.0, 100.0);
    assert_eq!(cost.cpu_millicores, 40.0);
    // KVM's counters are asked of the host at both ends, or say nothing.
    assert_eq!(cost.halt_poll_cpus, None);
    let mut after = after;
    before.vitals.halt_poll_ns = Some(5_000_000_000);
    after.vitals.halt_poll_ns = Some(155_000_000_000);
    let cost = Cost::of(&before, &before, &after, 1.0, 100.0);
    assert_eq!(cost.halt_poll_cpus, Some(1.5));
}

#[test]
fn sharing_is_the_mean_over_the_vmms_read_and_time_over_those_read_twice() {
    let close = |pss_mib: u64, ticks: u64| Close {
        pss_kib: pss_mib << 10,
        threads: BTreeMap::from([("fc_vcpu".to_owned(), ticks)]),
        files: ["the base".to_owned(), format!("a layer of {pss_mib}")].into(),
        beside_guest_kib: pss_mib << 11,
        ..Close::default()
    };
    let cpu = |ticks: u64| CpuTimes {
        cpus: 2,
        busy: ticks,
        idle: ticks,
        ..CpuTimes::default()
    };
    let mut before = host(1, &[], 0);
    before.vitals.cpu = cpu(0);
    before.closely = BTreeMap::from([(7, close(1, 10))]);
    let mut after = host(1, &[], 0);
    // A second on two CPUs, at a hundred ticks a second.
    after.vitals.cpu = cpu(100);
    after.closely = BTreeMap::from([(7, close(30, 20)), (8, close(10, 90))]);
    let shared = sharing(&before, &after).unwrap();
    assert_eq!((shared.vmms, shared.pss_mib), (2, 20.0));
    assert_eq!(shared.thread_millicores["fc_vcpu"], 100.0);
    assert_eq!((shared.files, shared.files_alone), (3, 2));
    assert_eq!(
        (shared.beside_guest_p50_mib, shared.beside_guest_p99_mib),
        (20.0, 60.0)
    );
    assert_eq!(sharing(&after, &before).unwrap().vmms, 1);
}

#[test]
fn the_large_files_of_a_vmm_are_its_images_and_no_library_and_no_memory() {
    let maps = "\
        7f0000000000-7f0000a00000 rw-p 00000000 fd:01 41                         /memory-base\n\
        7f0000a00000-7f0001000000 rw-p 00000000 00:00 0 \n\
        7f0001000000-7f0001800000 rw-p 01000000 fd:01 41                         /memory-base\n\
        7f0002000000-7f0004000000 r--s 00000000 00:3a 7                          /image (deleted)\n\
        7f0004000000-7f0004200000 r-xp 00000000 fd:01 9                          /usr/lib/libc.so.6\n\
        7f0010000000-7f0090000000 rw-s 00000000 00:01 12                         /memfd:ram (deleted)\n\
        7f0090000000-7f0110000000 rw-p 00000000 00:00 0                          [heap]\n";
    assert_eq!(
        large_files(maps),
        ["7f0002000000-7f0004000000", "7f0000000000-7f0000a00000"]
    );
    assert_eq!(large_files(""), Vec::<&str>::new());
}

#[test]
fn the_overhead_is_what_is_left_beside_the_guest_and_the_page_cache() {
    // Guest memory in two pieces of 48 MiB with 5 and 3 MiB of its own pages, an image of 80 MiB,
    // and 2 MiB of the VMM's heap.
    let smaps = "\
        7f0000000000-7f0003000000 rw-p 00000000 fd:01 41 /memory-base\n\
        Rss:               40960 kB\nAnonymous:          5120 kB\n\
        7f0003000000-7f0006000000 rw-p 00000000 00:00 0 \n\
        Rss:                3072 kB\nAnonymous:          3072 kB\n\
        7f0010000000-7f0015000000 r--s 00000000 00:3a 7 /image\n\
        Rss:               30720 kB\nAnonymous:             0 kB\n\
        7f0020000000-7f0021000000 rw-p 00000000 00:00 0 [heap]\n\
        Rss:                2048 kB\nAnonymous:          2048 kB\n";
    assert_eq!(guest_pages_kib(smaps), 8 << 10);
    // Guest memory in a memory file is resident and not anonymous.
    let shared = "7f0000000000-7f0010000000 rw-s 00000000 00:01 12 /memfd:ram (deleted)\n\
        Rss:                7168 kB\nAnonymous:             0 kB\n";
    assert_eq!(guest_pages_kib(shared), 7 << 10);
    let leaf = Leaf {
        current: 60 << 20,
        parts: MemoryParts {
            file: 45 << 20,
            shmem: 7 << 20,
            ..MemoryParts::default()
        },
        ..Leaf::default()
    };
    assert_eq!(leaf.beside(7 << 20), 15 << 20);
}

#[test]
fn a_vmm_hosts_a_vm_unless_it_is_of_the_stock() {
    let system = tempfile::Builder::new()
        .prefix("hosts-a-vm")
        .tempdir()
        .unwrap();
    let backend = BackendId::new(BackendKind::Firecracker, 0x5e1f, 1).unwrap();
    let run = RunDir::new(system.path(), backend);
    run.create(None).unwrap();
    let fresh = SystemTime::now();
    let aged = fresh + BUILDING_AGE + Duration::from_secs(10);
    assert!(
        !hosts_a_vm(system.path(), backend, fresh),
        "one still built"
    );
    assert!(hosts_a_vm(system.path(), backend, aged), "one left behind");
    std::fs::write(run.pool_marker(), b"{}").unwrap();
    assert!(
        !hosts_a_vm(system.path(), backend, aged),
        "one of the stock"
    );
    std::fs::remove_file(run.pool_marker()).unwrap();
    std::fs::write(run.owner_manifest(), b"{}").unwrap();
    assert!(
        hosts_a_vm(system.path(), backend, fresh),
        "one with an owner"
    );
}
