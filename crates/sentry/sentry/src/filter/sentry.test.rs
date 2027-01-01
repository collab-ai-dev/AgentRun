use super::*;
use crate::filter::bpf::{Data, TRAP, jumps_land_inside, run};

const TEXT: Range = (0x5555_0000_1000, 0x5555_0040_0000);
const VDSO: Range = (0x7fff_f7fc_0000, 0x7fff_f7fc_2000);
const IN: u64 = 0x5555_0020_0000;

fn prog(vdso: Option<Range>) -> Vec<Insn> {
    program(TEXT, vdso, &Features::default(), KILL_PROCESS).unwrap()
}

fn verdict(p: &[Insn], nr: u32, ip: u64, args: [u64; 6]) -> u32 {
    run(p, &Data::call(nr, ip, args)).unwrap().verdict
}

fn steps(p: &[Insn], nr: u32, args: [u64; 6]) -> usize {
    let r = run(p, &Data::call(nr, IN, args)).unwrap();
    assert_eq!(r.verdict, ALLOW);
    r.steps
}

fn args1(a1: u64) -> [u64; 6] {
    [0, a1, 0, 0, 0, 0]
}

#[test]
fn the_layout_has_its_counts_and_places() {
    let p = prog(None);
    assert_eq!(p.len(), 688);
    assert_eq!(prog(Some(VDSO)).len(), 696);
    assert!(jumps_land_inside(&p));
    assert!(jumps_land_inside(&prog(Some(VDSO))));
    assert_eq!(p[209].k, ALLOW);
    assert_eq!(p[209].code, super::super::bpf::RET);
    assert_eq!(p[686].k, KILL_PROCESS);
    assert_eq!(p[116].code, JEQ);
    assert_eq!(p[116].k, 0);
    assert_eq!(p[116].jt, 92, "the first table entry jumps 92 ahead");
    assert_eq!(p[207].k, 123);
    assert_eq!(p[208].code, super::super::bpf::JA);
    assert_eq!(p[210].k, nr::CLONE);
}

#[test]
fn the_hot_paths_take_14_18_and_16_steps() {
    let p = prog(Some(VDSO));
    assert_eq!(steps(&p, nr::READ, [0; 6]), 18);
    assert_eq!(steps(&p, nr::IOCTL, args1(u64::from(request::READ))), 14);
    assert_eq!(steps(&p, nr::FUTEX, args1(129)), 16);
}

#[test]
fn every_listed_call_passes_from_the_text() {
    let p = prog(Some(VDSO));
    for &n in &TABLE {
        assert_eq!(verdict(&p, n, IN, [u64::MAX; 6]), ALLOW, "{n}");
        assert_eq!(verdict(&p, n, TEXT.0, [0; 6]), ALLOW, "{n}");
        assert_eq!(verdict(&p, n, TEXT.1 - 1, [0; 6]), ALLOW, "{n}");
    }
    for &r in &IOCTL_REQUESTS {
        assert_eq!(
            verdict(&p, nr::IOCTL, IN, args1(u64::from(r))),
            ALLOW,
            "{r:#x}"
        );
    }
    for &op in &FUTEX_OPS {
        assert_eq!(verdict(&p, nr::FUTEX, IN, args1(u64::from(op))), ALLOW);
    }
    for &c in &FCNTL_COMMANDS {
        assert_eq!(verdict(&p, nr::FCNTL, IN, args1(u64::from(c))), ALLOW);
    }
}

#[test]
fn calls_from_outside_the_text_are_killed() {
    let p = prog(Some(VDSO));
    for ip in [
        TEXT.0 - 1,
        TEXT.1,
        IN + (1 << 32),
        IN - (1 << 32),
        0xffff_ffff_ff60_0000,
        0,
    ] {
        assert_eq!(verdict(&p, nr::READ, ip, [0; 6]), KILL_PROCESS, "{ip:#x}");
        assert_eq!(
            verdict(&p, nr::CLOCK_GETTIME, ip, [0; 6]),
            KILL_PROCESS,
            "{ip:#x}"
        );
    }
}

#[test]
fn only_clock_gettime_in_the_vdso_answers_enosys() {
    let p = prog(Some(VDSO));
    for ip in [VDSO.0, VDSO.0 + 0x800, VDSO.1 - 1] {
        assert_eq!(verdict(&p, nr::CLOCK_GETTIME, ip, [0; 6]), ERRNO | ENOSYS);
        assert_eq!(verdict(&p, nr::READ, ip, [0; 6]), KILL_PROCESS);
        assert_eq!(verdict(&p, 229, ip, [0; 6]), KILL_PROCESS);
    }
    assert_eq!(verdict(&p, nr::CLOCK_GETTIME, VDSO.1, [0; 6]), KILL_PROCESS);
    assert_eq!(
        verdict(&p, nr::CLOCK_GETTIME, VDSO.0 - 1, [0; 6]),
        KILL_PROCESS
    );
    let none = prog(None);
    assert_eq!(
        verdict(&none, nr::CLOCK_GETTIME, VDSO.0, [0; 6]),
        KILL_PROCESS
    );
    for no_range in [
        (VDSO.1, VDSO.0),
        (VDSO.0, VDSO.0),
        (0xffff_f000, 0x1_0000_1000),
    ] {
        assert_eq!(
            program(TEXT, Some(no_range), &Features::default(), KILL_PROCESS)
                .unwrap()
                .len(),
            688
        );
    }
}

#[test]
fn a_text_across_a_window_and_one_ending_on_a_boundary() {
    let across = (0x1_ffff_0000, 0x2_0001_0000);
    let p = program(across, None, &Features::default(), KILL_PROCESS).unwrap();
    assert_eq!(p.len(), 690);
    assert!(jumps_land_inside(&p));
    for ip in [across.0, 0x1_ffff_ffff, 0x2_0000_0000, across.1 - 1] {
        assert_eq!(verdict(&p, nr::READ, ip, [0; 6]), ALLOW, "{ip:#x}");
    }
    for ip in [across.0 - 1, across.1, 0x3_0000_8000, 0x0_ffff_8000] {
        assert_eq!(verdict(&p, nr::READ, ip, [0; 6]), KILL_PROCESS, "{ip:#x}");
    }
    let ends = (0x1_ffff_0000, 0x2_0000_0000);
    let q = program(ends, None, &Features::default(), KILL_PROCESS).unwrap();
    assert_eq!(q.len(), 688);
    assert_eq!(verdict(&q, nr::READ, 0x1_ffff_ffff, [0; 6]), ALLOW);
    assert_eq!(verdict(&q, nr::READ, 0x2_0000_0000, [0; 6]), KILL_PROCESS);
}

#[test]
fn another_architecture_and_x32_are_killed() {
    let p = prog(None);
    let mut d = Data::call(nr::READ, IN, [0; 6]);
    d.arch = 0x4000_0003;
    assert_eq!(run(&p, &d).unwrap().verdict, KILL_PROCESS);
    assert_eq!(verdict(&p, nr::READ | X32_BIT, IN, [0; 6]), KILL_PROCESS);
}

#[test]
fn refused_calls_and_requests() {
    let p = prog(None);
    for n in [
        59, 322, 101, 321, 425, 323, 298, 250, 165, 166, 155, 161, 308, 272, 2, 257, 304, 310, 311,
        175, 246, 317, 35, 230, 105, 106, 117, 119, 435, 32, 33, 39, 62, 200, 234, 470, 1000,
    ] {
        assert_eq!(verdict(&p, n, IN, [0; 6]), KILL_PROCESS, "{n}");
    }
    assert_eq!(verdict(&p, nr::IOCTL, IN, args1(0xC0B8_AE07)), KILL_PROCESS);
    assert_eq!(verdict(&p, nr::IOCTL, IN, args1(0)), KILL_PROCESS);
    assert_eq!(
        verdict(&p, nr::IOCTL, IN, args1(u64::from(request::OPEN_STATX))),
        KILL_PROCESS
    );
    for op in [6u64, 7, 8, 11, 12, 13, 134, 3, 4, 5, 9 | 128 | 256] {
        assert_eq!(verdict(&p, nr::FUTEX, IN, args1(op)), KILL_PROCESS, "{op}");
    }
    for cmd in [7u64, 8, 36, 37, 38, 1024, 1025] {
        assert_eq!(
            verdict(&p, nr::FCNTL, IN, args1(cmd)),
            KILL_PROCESS,
            "{cmd}"
        );
    }
    assert_eq!(
        verdict(&p, nr::SENDMSG, IN, [0, 0, 0x400_0040, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(verdict(&p, nr::SENDMSG, IN, [0, 0, 0x40, 0, 0, 0]), ALLOW);
    assert_eq!(
        verdict(&p, nr::SENDTO, IN, [0, 0, 0, 0x400_0000, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::CLONE, IN, [0x11, 0, 0, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::CLONE, IN, [0x7D_0F00, 0, 0, 0, 0, 0]),
        ALLOW
    );
    assert_eq!(
        verdict(&p, nr::SOCKETPAIR, IN, [2, 1, 0, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::MADVISE, IN, [0, 0, 14, 0, 0, 0]),
        KILL_PROCESS
    );
    for m in [4u64, 8] {
        assert_eq!(verdict(&p, nr::MADVISE, IN, [0, 0, m, 0, 0, 0]), ALLOW);
    }
}

#[test]
fn mmap_passes_the_sentry_s_flag_sets_and_refuses_each_of_five() {
    let p = prog(None);
    let ok = [
        0x22u64, 0x21, 0x32, 0x4022, 0x2_0022, 0x10_0022, 0x8022, 0x1, 0x11,
    ];
    for flags in ok {
        assert_eq!(
            verdict(&p, nr::MMAP, IN, [0, 4096, 3, flags, 0, 0]),
            ALLOW,
            "{flags:#x}"
        );
    }
    for bad in [0x4_0000u64, 0x100, 0x2000, 0x40, 0x8_0000] {
        assert_eq!(
            verdict(&p, nr::MMAP, IN, [0, 4096, 3, bad, 0, 0]),
            KILL_PROCESS
        );
        assert_eq!(
            verdict(&p, nr::MMAP, IN, [0, 4096, 3, bad | 0x22, 0, 0]),
            KILL_PROCESS
        );
    }
    assert_eq!(
        verdict(&p, nr::MMAP, IN, [0, 4096, 7, 0x22, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::MPROTECT, IN, [0, 4096, 5, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::MPROTECT, IN, [0, 4096, 3, u64::MAX, 0, 0]),
        ALLOW
    );
}

#[test]
fn sockets_take_nine_kinds_with_two_flags() {
    let p = prog(None);
    let ok: [(u64, u64, u64); 13] = [
        (1, 1, 0),
        (1, 2 | 0x80800, 7),
        (1, 5, 0),
        (2, 1, 0),
        (2, 1, 6),
        (2, 2, 17),
        (2, 2, 1),
        (10, 1, 6),
        (10, 2, 58),
        (16, 3, 0),
        (16, 2, 0),
        (2, 1 | 0x800, 0),
        (10, 2 | 0x8_0000, 0),
    ];
    for (f, t, pr) in ok {
        assert_eq!(
            verdict(&p, nr::SOCKET, IN, [f, t, pr, 0, 0, 0]),
            ALLOW,
            "{f} {t} {pr}"
        );
    }
    let bad: [(u64, u64, u64); 8] = [
        (2, 3, 0),
        (17, 3, 0),
        (2, 1, 132),
        (10, 2, 1),
        (16, 3, 9),
        (40, 1, 0),
        (2, 1 | 0x40, 0),
        (1, 3, 0),
    ];
    for (f, t, pr) in bad {
        assert_eq!(
            verdict(&p, nr::SOCKET, IN, [f, t, pr, 0, 0, 0]),
            KILL_PROCESS,
            "{f} {t} {pr}"
        );
    }
}

#[test]
fn options_follow_the_one_table_with_the_own_read() {
    let p = prog(None);
    assert_eq!(verdict(&p, nr::SETSOCKOPT, IN, [0, 6, 1, 0, 0, 0]), ALLOW);
    for timeout in [66, 67] {
        assert_eq!(
            verdict(&p, nr::SETSOCKOPT, IN, [0, 1, timeout, 0, 0, 0]),
            KILL_PROCESS
        );
    }
    assert_eq!(verdict(&p, nr::GETSOCKOPT, IN, [0, 1, 17, 0, 0, 0]), ALLOW);
    assert_eq!(
        verdict(&p, nr::SETSOCKOPT, IN, [0, 1, 17, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::GETSOCKOPT, IN, [0, 1, 66, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::SETSOCKOPT, IN, [0, 1, 26, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::SETSOCKOPT, IN, [0, 1, 51, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::SETSOCKOPT, IN, [0, 17, 100, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::SETSOCKOPT, IN, [0, 2, 1, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(verdict(&p, nr::SETSOCKOPT, IN, [0, 270, 1, 0, 0, 0]), ALLOW);
    let sets: usize = filter_pairs(OptionCall::Set, &Features::default())
        .iter()
        .map(|(_, n)| n.len())
        .sum();
    let gets: usize = filter_pairs(OptionCall::Get, &Features::default())
        .iter()
        .map(|(_, n)| n.len())
        .sum();
    assert_eq!((sets, gets), (115, 116));
}

#[test]
fn flags_of_pipes_eventfds_and_memory_files() {
    let p = prog(None);
    assert_eq!(
        verdict(&p, nr::PIPE2, IN, [0, 0x8_0800 | 0x4000, 0, 0, 0, 0]),
        ALLOW
    );
    assert_eq!(
        verdict(&p, nr::PIPE2, IN, [0, 0x80, 0, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::EVENTFD2, IN, [0, 0x8_0801, 0, 0, 0, 0]),
        ALLOW
    );
    assert_eq!(
        verdict(&p, nr::EVENTFD2, IN, [0, 0x2, 0, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(verdict(&p, nr::MEMFD_CREATE, IN, [0, 3, 0, 0, 0, 0]), ALLOW);
    assert_eq!(
        verdict(&p, nr::MEMFD_CREATE, IN, [0, 4, 0, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::MKNODAT, IN, [0, 0, 0o010_644, 0, 0, 0]),
        ALLOW
    );
    assert_eq!(
        verdict(&p, nr::MKNODAT, IN, [0, 0, 0o020_644, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(verdict(&p, nr::FALLOCATE, IN, [0, 0x13, 0, 0, 0, 0]), ALLOW);
    assert_eq!(
        verdict(&p, nr::FALLOCATE, IN, [0, 0x20, 0, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(verdict(&p, nr::RENAMEAT2, IN, [0, 0, 0, 0, 3, 0]), ALLOW);
    assert_eq!(
        verdict(&p, nr::RENAMEAT2, IN, [0, 0, 0, 0, 4, 0]),
        KILL_PROCESS
    );
    assert_eq!(verdict(&p, nr::DUP3, IN, [0, 0, 0x8_0000, 0, 0, 0]), ALLOW);
    assert_eq!(verdict(&p, nr::DUP3, IN, [0, 0, 0, 0, 0, 0]), KILL_PROCESS);
    assert_eq!(verdict(&p, nr::PRCTL, IN, [29, 0, 0, 0, 0, 0]), ALLOW);
    assert_eq!(
        verdict(&p, nr::PRCTL, IN, [15, 0, 0, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::SETPRIORITY, IN, [1, 0, 0, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::MEMBARRIER, IN, [8, 0, 0, 0, 0, 0]),
        KILL_PROCESS
    );
    assert_eq!(
        verdict(&p, nr::SCHED_RR_GET_INTERVAL, IN, [5, 0, 0, 0, 0, 0]),
        KILL_PROCESS
    );
}

#[test]
fn the_report_build_traps_instead() {
    let p = program(TEXT, None, &Features::default(), TRAP).unwrap();
    assert_eq!(verdict(&p, nr::EXECVE, IN, [0; 6]), TRAP);
    assert_eq!(verdict(&p, nr::READ, TEXT.1, [0; 6]), KILL_PROCESS);
}

#[test]
fn what_a_start_closes_of_the_sockets_is_not_in_the_filter() {
    let of = |features: Features| program(TEXT, None, &features, KILL_PROCESS).unwrap();
    let open = Features::default();
    let set = |p: &[Insn], level, name| verdict(p, nr::SETSOCKOPT, IN, [0, level, name, 0, 0, 0]);
    let get = |p: &[Insn], level, name| verdict(p, nr::GETSOCKOPT, IN, [0, level, name, 0, 0, 0]);

    let p = of(Features {
        multicast: false,
        ..open
    });
    for (level, name) in [(0, 35), (0, 46), (41, 20), (41, 42)] {
        assert_eq!(set(&p, level, name), KILL_PROCESS, "{level} {name}");
        assert_eq!(set(&prog(None), level, name), ALLOW, "{level} {name}");
    }
    // The time to live of what goes to a group is a field of the socket.
    assert_eq!(set(&p, 0, 33), ALLOW);

    let p = of(Features {
        urgent_data: false,
        ..open
    });
    let urgent = |p: &[Insn]| {
        [
            verdict(p, nr::SENDMSG, IN, [0, 0, 0x41, 0, 0, 0]),
            verdict(p, nr::SENDTO, IN, [0, 0, 0, 0x41, 0, 0]),
        ]
    };
    assert_eq!(urgent(&p), [KILL_PROCESS; 2]);
    assert_eq!(urgent(&prog(None)), [ALLOW; 2]);
    assert_eq!(verdict(&p, nr::IOCTL, IN, args1(0x8905)), ALLOW);

    let p = of(Features {
        congestion_control: false,
        ..open
    });
    assert_eq!(set(&p, 6, 13), KILL_PROCESS);
    assert_eq!(get(&p, 6, 13), ALLOW, "the sentry reads the one it has");

    let p = of(Features {
        socket_timestamps: false,
        ..open
    });
    for name in [29, 35, 63, 64] {
        assert_eq!(set(&p, 1, name), KILL_PROCESS);
        assert_eq!(get(&p, 1, name), KILL_PROCESS);
    }
    assert_eq!(verdict(&p, nr::IOCTL, IN, args1(0x8906)), KILL_PROCESS);
    assert_eq!(verdict(&p, nr::IOCTL, IN, args1(0x8905)), ALLOW);
    assert!(jumps_land_inside(&p));
}
