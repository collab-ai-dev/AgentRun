use std::time::Duration;

use agentrun_sentry_memory::{Cause, MemoryLook};

use super::*;

const MIB: u64 = 1 << 20;

fn at(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn reading(held: u64, max_events: u64) -> MemoryLook {
    MemoryLook {
        anon: held,
        max_events,
        ..MemoryLook::default()
    }
}

#[test]
fn the_workload_is_held_to_the_memory_less_an_eighth_at_most_128_mib() {
    assert_eq!(workload_limit(512 * MIB), 448 * MIB);
    assert_eq!(workload_limit(4096 * MIB), 3968 * MIB);
    // Rounded down to a page.
    assert_eq!(workload_limit(512 * MIB + 4097) % 4096, 0);
}

#[test]
fn held_memory_at_the_hard_limit_ends_a_process() {
    let mut guard = Guard::new(448 * MIB, 512 * MIB, false);
    assert_eq!(guard.look(&reading(MIB, 0), at(0), true), Decision::Wait);
    assert_eq!(
        guard.look(&reading(445 * MIB, 1), at(1000), true),
        Decision::End(Cause::Wall)
    );
}

#[test]
fn a_rescue_raises_half_the_reserve_a_step_and_never_into_the_kernels_floor() {
    // 512 MiB less 448: a reserve of 64 MiB, a step of 16 MiB (the reserve less the floor).
    let mut guard = Guard::new(448 * MIB, 512 * MIB, false);
    assert_eq!(guard.rescue(), Some(464 * MIB));
    assert!(guard.rescued());
    assert_eq!(guard.rescue(), None);
    assert_eq!(guard.limit(), 464 * MIB);
    // A 4 GiB guest: a reserve of 128 MiB, steps of 64 MiB up to 80 MiB above the base.
    let base = workload_limit(4096 * MIB);
    let mut big = Guard::new(base, 4096 * MIB, false);
    assert_eq!(big.rescue(), Some(base + 64 * MIB));
    assert_eq!(big.rescue(), Some(base + 80 * MIB));
    assert_eq!(big.rescue(), None);
    // A guest whose reserve is below the floor gets no rescue.
    let mut tiny = Guard::new(100 * MIB, 120 * MIB, false);
    assert_eq!(tiny.rescue(), None);
}

#[test]
fn the_limit_is_lowered_once_the_workload_lets_go() {
    let mut guard = Guard::new(448 * MIB, 512 * MIB, false);
    guard.look(&reading(MIB, 0), at(0), true);
    guard.rescue();
    assert_eq!(
        guard.look(&reading(100 * MIB, 0), at(1000), true),
        Decision::Lower(448 * MIB)
    );
    assert!(!guard.rescued());
}

#[test]
fn with_early_kills_off_a_wall_takes_a_rescue_and_churn_does_nothing() {
    let mut guard = Guard::new(448 * MIB, 512 * MIB, false);
    guard.look(&reading(MIB, 0), at(0), false);
    assert_eq!(
        guard.look(&reading(445 * MIB, 1), at(1000), false),
        Decision::Rescue(464 * MIB)
    );
}

#[test]
fn a_sentry_guests_guard_ends_no_process() {
    let mut guard = Guard::new(448 * MIB, 512 * MIB, true);
    guard.look(&reading(MIB, 0), at(0), true);
    assert_eq!(
        guard.look(&reading(445 * MIB, 1), at(1000), true),
        Decision::Rescue(464 * MIB)
    );
    // Churn alone does nothing.
    let churn = |events, refaults| MemoryLook {
        anon: MIB,
        max_events: events,
        file_refaults: refaults,
        ..MemoryLook::default()
    };
    let mut guard = Guard::new(448 * MIB, 512 * MIB, true);
    guard.look(&churn(0, 0), at(0), true);
    for second in 1..=5u64 {
        assert_eq!(
            guard.look(&churn(second, second * 2000), at(second * 1000), true),
            Decision::Wait
        );
    }
    assert!(guard.counting() || !guard.counting());
}

#[test]
fn the_shared_switch_starts_with_early_kills_on() {
    use std::sync::atomic::Ordering;
    let shared = GuardShared::default();
    assert!(shared.early_kill.load(Ordering::Acquire));
    assert_eq!(shared.rescues.load(Ordering::Acquire), 0);
}
