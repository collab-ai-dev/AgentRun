use super::*;

fn candidate(pid: u32, resident_pages: u64, oom_score_adj: i32) -> Candidate {
    Candidate {
        pid,
        resident_pages,
        oom_score_adj,
    }
}

fn choose(rule: ChoiceRule, limit_pages: u64, candidates: &[Candidate]) -> Option<u32> {
    let mut choice = Choice::new(rule, limit_pages);
    for c in candidates {
        choice.consider(*c);
    }
    choice.victim().map(|c| c.pid)
}

#[test]
fn the_choice_is_the_kernels() {
    // A limit of 100,000 pages: each point of adjustment weighs 100 pages.
    let candidates = [
        candidate(10, 5000, 0),
        candidate(11, 4000, 20),  // 4000 + 2000
        candidate(12, 9000, -50), // 9000 - 5000
    ];
    assert_eq!(choose(ChoiceRule::Kernel, 100_000, &candidates), Some(11));
}

#[test]
fn the_kernel_rule_passes_over_no_resident_page_and_minus_1000() {
    let candidates = [
        candidate(10, 0, 1000),
        candidate(11, 9000, -1000),
        candidate(12, 1, 0),
    ];
    assert_eq!(choose(ChoiceRule::Kernel, 100_000, &candidates), Some(12));
    assert_eq!(
        choose(ChoiceRule::Kernel, 100_000, &[candidate(11, 9000, -1000)]),
        None
    );
    assert_eq!(choose(ChoiceRule::Kernel, 100_000, &[]), None);
}

#[test]
fn the_guard_never_ends_pid_1_nor_a_process_below_the_margin() {
    let rule = ChoiceRule::Guard { margin_pages: 256 };
    let candidates = [candidate(1, 1 << 20, 1000), candidate(20, 255, 1000)];
    assert_eq!(choose(rule, 100_000, &candidates), None);
    assert_eq!(choose(rule, 100_000, &[candidate(20, 256, 0)]), Some(20));
}

#[test]
fn the_guard_takes_a_negative_adjustment_only_where_nothing_else_is_worth_ending() {
    let rule = ChoiceRule::Guard { margin_pages: 100 };
    let candidates = [
        candidate(30, 50_000, -900),
        candidate(31, 300, 0),
        candidate(32, 90_000, -1000),
    ];
    assert_eq!(choose(rule, 100_000, &candidates), Some(31));
    // Without a process at zero or above, the negative one goes before the one at -1,000.
    assert_eq!(choose(rule, 100_000, &candidates[..1]), Some(30));
    assert_eq!(
        choose(rule, 100_000, &[candidates[0], candidates[2]]),
        Some(30)
    );
    // One at -1,000 is taken last of all.
    assert_eq!(choose(rule, 100_000, &candidates[2..]), Some(32));
}

#[test]
fn equal_scores_keep_the_first() {
    let candidates = [candidate(40, 500, 0), candidate(41, 500, 0)];
    assert_eq!(choose(ChoiceRule::Kernel, 100_000, &candidates), Some(40));
}
