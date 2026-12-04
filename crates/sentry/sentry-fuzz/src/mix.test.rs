use super::*;

fn bases() -> Bases {
    Bases {
        pool: 0x7000_0000_0000,
        targets: [3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
        pid: 2,
        pidfd: 13,
    }
}

#[test]
fn every_bucket_lands_where_it_says() {
    let b = bases();
    let mut rng = Rng::new(7);
    for _ in 0..100_000 {
        let mut probe = rng;
        let bucket = probe.below(12);
        let v = argument(&mut rng, &b);
        match bucket {
            0 => assert_eq!(v, 0),
            1 => assert_eq!(v, u64::MAX),
            2 => assert!(v < 64),
            3 => assert_eq!(v.count_ones(), 1),
            4 => assert!(v >= b.pool && v < b.pool + POOL_BYTES),
            5 => assert!(v > b.pool + POOL_BYTES - 32 && v <= b.pool + POOL_BYTES),
            6 => assert!(KERNEL_ADDRESSES.contains(&v)),
            7 => assert!(b.targets.contains(&(v as i64))),
            8 => assert!(v.is_multiple_of(PAGE) && v < 16 * PAGE),
            9 => assert!((v - b.pool).is_multiple_of(PAGE) && v < b.pool + 6 * PAGE),
            _ => {}
        }
    }
}

#[test]
fn a_seed_makes_the_same_draws() {
    let mut a = CallMix::new(42, bases(), 2);
    let mut b = CallMix::new(42, bases(), 2);
    for _ in 0..DRAWS {
        assert_eq!(a.next_draw(), b.next_draw());
    }
}

#[test]
fn skipped_calls_are_never_made_and_draw_nothing_more() {
    let mut mix = CallMix::new(1, bases(), 2);
    let mut seen_skip = false;
    for _ in 0..100_000 {
        let before = mix.rng;
        match mix.next_draw() {
            Draw::Skipped { nr } => {
                seen_skip = true;
                assert!(SKIPPED.contains(&nr));
                let mut r = before;
                r.below(CALL_RANGE);
                assert_eq!(r, mix.rng, "a skipped call drew more");
            }
            Draw::Call(c) => assert!(!SKIPPED.contains(&c.nr)),
            Draw::Lost { nr } => assert!(PINNED.contains(&nr)),
        }
    }
    assert!(seen_skip);
}

#[test]
fn pinned_calls_run_about_one_time_in_16_and_aim_at_the_child() {
    let mut mix = CallMix::new(3, bases(), 77);
    let (mut made, mut lost) = (0u32, 0u32);
    for _ in 0..150_000 {
        match mix.next_draw() {
            Draw::Lost { .. } => lost += 1,
            Draw::Call(c) if PINNED.contains(&c.nr) => {
                made += 1;
                match c.nr {
                    nr::KILL => assert_eq!(c.args[0], 2),
                    nr::TKILL => assert_eq!(c.args[0], 77),
                    nr::TGKILL => assert_eq!((c.args[0], c.args[1]), (2, 77)),
                    nr::PIDFD_SEND_SIGNAL => assert_eq!(c.args[0], 13),
                    _ => assert_eq!(c.args[0], 0),
                }
            }
            _ => {}
        }
    }
    let share = f64::from(made) / f64::from(made + lost);
    assert!((0.04..0.09).contains(&share), "{share}");
}

#[test]
fn trace_and_process_memory_calls_always_aim_at_the_child() {
    let mut mix = CallMix::new(5, bases(), 77);
    let mut seen = 0;
    for _ in 0..150_000 {
        if let Draw::Call(c) = mix.next_draw() {
            match c.nr {
                nr::PTRACE => {
                    assert_eq!(c.args[1], 77);
                    seen += 1;
                }
                nr::PROCESS_VM_READV | nr::PROCESS_VM_WRITEV => {
                    assert_eq!(c.args[0], 2);
                    seen += 1;
                }
                _ => {}
            }
        }
    }
    assert!(seen > 0);
}

#[test]
fn timer_calls_take_good_arguments_one_time_in_2() {
    let b = bases();
    let mut mix = CallMix::new(9, b, 2);
    let (mut good, mut drawn) = (0u32, 0u32);
    let slots = b.pool + TIMER_PAGE * PAGE..b.pool + (TIMER_PAGE + 1) * PAGE;
    for _ in 0..150_000 {
        let Draw::Call(c) = mix.next_draw() else {
            continue;
        };
        if !TIMER_CALLS.contains(&c.nr) {
            continue;
        }
        drawn += 1;
        let settled = match c.nr {
            nr::SETITIMER | nr::TIMER_SETTIME => c.slot.is_some(),
            nr::TIMER_CREATE => c.slot.is_some(),
            nr::TIMER_GETTIME => c.args[0] < 8 && slots.contains(&c.args[1]),
            _ => c.args[0] < 8,
        };
        if let Some(s) = c.slot {
            assert!(slots.contains(&s.addr) && (s.addr - slots.start).is_multiple_of(TIMER_SLOT));
            good += 1;
            if c.nr == nr::SETITIMER {
                assert!(c.args[0] < 3 && c.args[1] == s.addr && c.args[2] == 0);
                let us = i64::from_le_bytes(s.data()[8..16].try_into().unwrap());
                assert!((1..=4000).contains(&us));
            }
            if c.nr == nr::TIMER_CREATE {
                assert!(c.args[0] < 4);
                assert!(c.args[1] == 0 || c.args[1] == s.addr);
                let signo = u32::from_le_bytes(s.data()[8..12].try_into().unwrap());
                assert!(TIMER_SIGNALS.contains(&signo));
            }
        } else if settled {
            good += 1;
        }
    }
    let share = f64::from(good) / f64::from(drawn);
    assert!((0.4..0.65).contains(&share), "{share}");
}

#[test]
fn a_child_draws_its_pool_then_signals_then_threads_then_its_first_seed() {
    let b = bases();
    let mut child = ChildRng::new(11);
    let mut pool = vec![0u64; POOL_WORDS];
    child.pool(&mut pool);
    let mut r = Rng::new(11);
    for w in &pool {
        assert_eq!(*w, r.word());
    }
    let plan = child.signals(&b);
    let ignore = r.below(4) != 0;
    assert_eq!(plan.ignore, ignore);
    if ignore && r.below(3) == 0 {
        r.below(16);
        r.below(4000);
    }
    let threads = child.threads(&b);
    for t in &threads {
        assert_eq!(t.flags & THREAD_FLAGS, THREAD_FLAGS);
        let mut flags = THREAD_FLAGS;
        for o in THREAD_OPTIONS {
            if r.below(2) == 0 {
                flags |= o;
            }
        }
        assert_eq!(t.flags, flags);
        assert_eq!(t.seed, r.word());
        for _ in 0..3 {
            argument(&mut r, &b);
        }
        assert_eq!(t.clone3, r.below(2) == 1);
    }
    assert_eq!(child.first_seed(), r.word());
}

#[test]
fn three_children_in_four_ignore_the_timer_signals() {
    let mut parent = ParentRng::new(cli_default());
    let (mut ignore, mut armed) = (0u32, 0u32);
    let n = 4_000u32;
    for _ in 0..n {
        let mut child = ChildRng::new(parent.child_seed());
        let mut pool = vec![0u64; POOL_WORDS];
        child.pool(&mut pool);
        let plan = child.signals(&bases());
        if plan.ignore {
            ignore += 1;
        }
        if plan.prof_timer.is_some() {
            armed += 1;
        }
    }
    let share = f64::from(ignore) / f64::from(n);
    assert!((0.71..0.79).contains(&share), "{share}");
    let armed_share = f64::from(armed) / f64::from(ignore);
    assert!((0.29..0.38).contains(&armed_share), "{armed_share}");
}

fn cli_default() -> u64 {
    crate::cli::DEFAULT_SEED
}
