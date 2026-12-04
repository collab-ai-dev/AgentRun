use std::time::Duration;

use super::*;

const LIMIT: u64 = 64 << 20;
const MIB: u64 = 1 << 20;

fn at(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// A reading with `held` bytes of anonymous memory, 16 MiB of page cache and the given counts.
fn reading(held: u64, high: u64, max: u64, refaults: u64) -> MemoryLook {
    MemoryLook {
        anon: held,
        file: 16 * MIB,
        high_events: high,
        max_events: max,
        file_refaults: refaults,
        ..MemoryLook::default()
    }
}

/// Pages a second that churn for a page cache of 16 MiB: the floor of 1,024 pages, which is
/// also a quarter of its 4,096 pages.
const CHURN: u64 = 1024;

#[test]
fn the_first_look_only_sets_the_base() {
    let mut judge = Judge::new(JudgeLimit::Soft);
    assert_eq!(
        judge.look(&reading(LIMIT, 9, 9, 0), at(0), LIMIT),
        Verdict::Wait
    );
}

#[test]
fn held_memory_at_the_limit_ends_a_process() {
    let mut judge = Judge::new(JudgeLimit::Soft);
    judge.look(&reading(10 * MIB, 0, 0, 0), at(0), LIMIT);
    assert_eq!(
        judge.look(&reading(LIMIT - MIB, 1, 0, 0), at(100), LIMIT),
        Verdict::End(Cause::Wall)
    );
}

#[test]
fn page_cache_at_the_limit_is_left_to_reclaim() {
    let mut judge = Judge::new(JudgeLimit::Soft);
    judge.look(&reading(10 * MIB, 0, 0, 0), at(0), LIMIT);
    // At the limit, but the held memory is far below it and nothing churns.
    assert_eq!(
        judge.look(&reading(10 * MIB, 1, 0, 0), at(1000), LIMIT),
        Verdict::Wait
    );
    assert_eq!(
        judge.look(&reading(10 * MIB, 2, 0, 1), at(2000), LIMIT),
        Verdict::Wait
    );
}

#[test]
fn nothing_new_at_the_limit_needs_nothing() {
    let mut judge = Judge::new(JudgeLimit::Soft);
    judge.look(&reading(LIMIT, 5, 5, 0), at(0), LIMIT);
    assert_eq!(
        judge.look(&reading(LIMIT, 5, 5, 0), at(1000), LIMIT),
        Verdict::Wait
    );
}

#[test]
fn three_churning_looks_end_a_process() {
    let mut judge = Judge::new(JudgeLimit::Soft);
    judge.look(&reading(MIB, 0, 0, 0), at(0), LIMIT);
    assert_eq!(
        judge.look(&reading(MIB, 1, 0, CHURN), at(1000), LIMIT),
        Verdict::Wait
    );
    assert_eq!(judge.churn_count(), 1);
    assert_eq!(
        judge.look(&reading(MIB, 2, 0, 2 * CHURN), at(2000), LIMIT),
        Verdict::Wait
    );
    assert_eq!(judge.churn_count(), 2);
    assert_eq!(
        judge.look(&reading(MIB, 3, 0, 3 * CHURN), at(3000), LIMIT),
        Verdict::End(Cause::Churn)
    );
    assert_eq!(judge.churn_count(), 0);
}

#[test]
fn the_churn_floor_is_a_quarter_of_the_page_cache_when_that_is_larger() {
    let mut judge = Judge::new(JudgeLimit::Soft);
    let big_cache = |high, refaults| MemoryLook {
        file: 64 * MIB,
        high_events: high,
        file_refaults: refaults,
        ..MemoryLook::default()
    };
    // 64 MiB is 16,384 pages; a quarter is 4,096 pages a second.
    judge.look(&big_cache(0, 0), at(0), LIMIT);
    judge.look(&big_cache(1, 4095), at(1000), LIMIT);
    assert_eq!(judge.churn_count(), 0);
    judge.look(&big_cache(2, 4095 + 4096), at(2000), LIMIT);
    assert_eq!(judge.churn_count(), 1);
}

#[test]
fn a_churn_at_the_soft_limit_counts_only_for_a_judge_of_the_soft_limit() {
    let mut judge = Judge::new(JudgeLimit::Hard);
    judge.look(&reading(MIB, 0, 0, 0), at(0), LIMIT);
    for second in 1..=5 {
        assert_eq!(
            judge.look(
                &reading(MIB, second, 0, second * CHURN),
                at(second * 1000),
                LIMIT
            ),
            Verdict::Wait
        );
        assert_eq!(judge.churn_count(), 0);
    }
    // A charge at the hard limit counts for the hard judge.
    let mut judge = Judge::new(JudgeLimit::Hard);
    judge.look(&reading(MIB, 0, 0, 0), at(0), LIMIT);
    judge.look(&reading(MIB, 0, 1, CHURN), at(1000), LIMIT);
    judge.look(&reading(MIB, 0, 2, 2 * CHURN), at(2000), LIMIT);
    assert_eq!(
        judge.look(&reading(MIB, 0, 3, 3 * CHURN), at(3000), LIMIT),
        Verdict::End(Cause::Churn)
    );
}

#[test]
fn a_look_without_churn_starts_the_count_again() {
    let mut judge = Judge::new(JudgeLimit::Soft);
    judge.look(&reading(MIB, 0, 0, 0), at(0), LIMIT);
    judge.look(&reading(MIB, 1, 0, CHURN), at(1000), LIMIT);
    judge.look(&reading(MIB, 2, 0, 2 * CHURN), at(2000), LIMIT);
    assert_eq!(judge.churn_count(), 2);
    // A slow second at the limit clears the count.
    judge.look(&reading(MIB, 3, 0, 2 * CHURN + 10), at(3000), LIMIT);
    assert_eq!(judge.churn_count(), 0);
    // So does a look below the limit.
    judge.look(&reading(MIB, 4, 0, 3 * CHURN + 10), at(4000), LIMIT);
    assert_eq!(judge.churn_count(), 1);
    judge.look(&reading(MIB, 4, 0, 4 * CHURN), at(5000), LIMIT);
    assert_eq!(judge.churn_count(), 0);
}

#[test]
fn a_look_after_a_long_quiet_says_nothing_of_a_rate() {
    let mut judge = Judge::new(JudgeLimit::Soft);
    judge.look(&reading(MIB, 0, 0, 0), at(0), LIMIT);
    // Ten seconds later, more than enough refaults for any rate: the look is too far from its
    // base to count.
    judge.look(&reading(MIB, 1, 0, 100 * CHURN), at(10_000), LIMIT);
    assert_eq!(judge.churn_count(), 0);
}

#[test]
fn looks_more_often_than_a_second_still_need_three_seconds() {
    let mut judge = Judge::new(JudgeLimit::Soft);
    judge.look(&reading(MIB, 0, 0, 0), at(0), LIMIT);
    let mut ended_at = None;
    for step in 1..=40u64 {
        let ms = step * 100;
        let verdict = judge.look(&reading(MIB, step, 0, step * CHURN), at(ms), LIMIT);
        if verdict == Verdict::End(Cause::Churn) {
            ended_at = Some(ms);
            break;
        }
    }
    assert_eq!(ended_at, Some(3000));
}

#[test]
fn a_kernels_kill_is_not_followed_by_the_watchs() {
    let mut judge = Judge::new(JudgeLimit::Soft);
    judge.look(&reading(MIB, 0, 0, 0), at(0), LIMIT);
    let mut killed = reading(LIMIT, 1, 1, 0);
    killed.oom_kills = 1;
    assert_eq!(judge.look(&killed, at(100), LIMIT), Verdict::Wait);
    // The kernel's kill starts the gap: a wall within 2 s waits.
    let mut wall = reading(LIMIT, 2, 1, 0);
    wall.oom_kills = 1;
    assert_eq!(judge.look(&wall, at(1000), LIMIT), Verdict::Wait);
    let mut later = reading(LIMIT, 3, 1, 0);
    later.oom_kills = 1;
    assert_eq!(
        judge.look(&later, at(2200), LIMIT),
        Verdict::End(Cause::Wall)
    );
}

#[test]
fn the_gap_holds_two_seconds_and_a_lifted_gap_lets_the_next_end_go_at_once() {
    let mut judge = Judge::new(JudgeLimit::Soft);
    judge.look(&reading(MIB, 0, 0, 0), at(0), LIMIT);
    assert_eq!(
        judge.look(&reading(LIMIT, 1, 0, 0), at(100), LIMIT),
        Verdict::End(Cause::Wall)
    );
    assert_eq!(
        judge.look(&reading(LIMIT, 2, 0, 0), at(500), LIMIT),
        Verdict::Wait
    );
    judge.lift_gap();
    assert_eq!(
        judge.look(&reading(LIMIT, 3, 0, 0), at(600), LIMIT),
        Verdict::End(Cause::Wall)
    );
    // An end starts the gap again.
    assert_eq!(
        judge.look(&reading(LIMIT, 4, 0, 0), at(700), LIMIT),
        Verdict::Wait
    );
    assert_eq!(
        judge.look(&reading(LIMIT, 5, 0, 0), at(2600), LIMIT),
        Verdict::End(Cause::Wall)
    );
}

#[test]
fn a_charge_at_the_hard_limit_is_the_wall_only_for_a_judge_of_the_soft_limit() {
    // Held memory is far below the limit, but a charge reached memory.max.
    let mut soft = Judge::new(JudgeLimit::Soft);
    soft.look(&reading(MIB, 0, 0, 0), at(0), LIMIT);
    assert_eq!(
        soft.look(&reading(MIB, 0, 1, 0), at(100), LIMIT),
        Verdict::End(Cause::Wall)
    );
    let mut hard = Judge::new(JudgeLimit::Hard);
    hard.look(&reading(MIB, 0, 0, 0), at(0), LIMIT);
    assert_eq!(
        hard.look(&reading(MIB, 0, 1, 0), at(100), LIMIT),
        Verdict::Wait
    );
}

#[test]
fn the_gap_alone() {
    let mut gap = Gap::default();
    assert!(!gap.holds(at(0)));
    gap.start(at(1000));
    assert!(gap.holds(at(1000)));
    assert!(gap.holds(at(2999)));
    assert!(!gap.holds(at(3000)));
    gap.lift();
    assert!(!gap.holds(at(1500)));
    assert_eq!(Cause::Wall.as_byte(), 0);
    assert_eq!(Cause::Churn.as_byte(), 1);
}
