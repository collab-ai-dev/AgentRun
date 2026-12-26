use clap::Parser as _;

use super::*;

#[test]
fn a_guest_is_kept_for_the_dwell_and_at_most_its_spread() {
    let args = LevelArgs::parse_from(["agentrun-bench", "--level", "churn", "--token", "t"]);
    let kept: Vec<Duration> = (0..1_000).map(|turn| dwell(&args, turn)).collect();
    assert!(kept.iter().all(|kept| (10..15).contains(&kept.as_secs())));
    let mean = kept.iter().sum::<Duration>() / 1_000;
    assert!((12_400..12_600).contains(&mean.as_millis()), "{mean:?}");
}

#[test]
fn what_a_node_still_holds_of_the_guests_is_named() {
    let before = BTreeMap::from([("agentrun_process_pool_available".to_owned(), 3.0)]);
    let now = |living: f64, pool: f64| {
        [
            ("agentrun_sandboxes{state=\"running\"}".to_owned(), living),
            ("agentrun_process_pool_available".to_owned(), pool),
        ]
        .into_iter()
    };
    assert_eq!(above(&before, now(0.0, 23.0), 10), Vec::<String>::new());
    let left = above(&before, now(1.0, 24.0), 10);
    assert_eq!(left.len(), 2, "{left:?}");
}
