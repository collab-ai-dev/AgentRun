use super::*;

fn args() -> Args {
    Args {
        counts: vec![2],
        interval_secs: 5,
        build_secs: 4,
        failed_refills: 0,
        window_secs: 300,
        takes: None,
        seed: 1,
        check: false,
        broken: false,
    }
}

fn count(count: u64) -> Count {
    Count {
        count,
        interval_secs: 5,
        failed_refills: 0,
        short_at: None,
        refills: 0,
        creates: true,
    }
}

#[test]
fn a_take_builds_its_replacement_at_once() {
    // One take at second 1, and its replacement from 5 on: one unit less for four seconds.
    let mut takes = vec![0; 20];
    takes[1] = 1;
    let of = play("one", &takes, 2, &mut count(2), &args());
    assert_eq!((of.takes, of.misses, of.created, of.left), (1, 0, 3, 2));
    assert_eq!(of.idle_unit_seconds, 40 - 4);
    assert_eq!(wrong(&of), Vec::<String>::new());
}

#[test]
fn a_refill_that_failed_waits_until_its_shortfall_stood_for_a_round() {
    // The round at 5 sees the shortfall, the one at 10 creates, and the unit is there from 14 on.
    let mut takes = vec![0; 20];
    takes[1] = 1;
    let mut rule = count(2);
    rule.failed_refills = 1;
    let of = play("one", &takes, 2, &mut rule, &args());
    assert_eq!((of.misses, of.created, of.left), (0, 3, 2));
    assert_eq!(of.idle_unit_seconds, 40 - 13);
}

#[test]
fn a_burst_above_the_count_misses_what_the_stock_does_not_hold() {
    let mut takes = vec![0; 30];
    takes[2] = 5;
    let of = play("burst", &takes, 2, &mut count(2), &args());
    assert_eq!((of.takes, of.misses), (5, 3));
}

#[test]
fn the_rate_rule_keeps_nothing_once_nobody_comes() {
    let mut rate = Rate {
        count: 8,
        lead_secs: 9,
        window_secs: 300,
        taken: VecDeque::new(),
    };
    let of = play("nobody", &[0; 60], 8, &mut rate, &args());
    assert_eq!((of.ended, of.left), (8, 0));
}

#[test]
fn a_seed_fixes_the_patterns() {
    assert_eq!(patterns(7), patterns(7));
    assert_ne!(patterns(7), patterns(8));
    let takes: Vec<u64> = patterns(1)
        .iter()
        .map(|(_, each)| each.iter().sum())
        .collect();
    assert!(takes.iter().all(|sum| *sum > 10), "{takes:?}");
}

#[test]
fn a_unit_that_is_nowhere_is_found() {
    let mut of = play("one", &[1, 0, 0], 2, &mut count(2), &args());
    of.left -= 1;
    assert_eq!(
        wrong(&of),
        ["3 units were created, and 2 are accounted for"]
    );
}
