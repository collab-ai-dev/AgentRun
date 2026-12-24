use super::*;

#[test]
fn the_lag_is_the_age_of_the_oldest_stamp_the_horizon_has_not_reached() {
    let start = Instant::now();
    let at = |secs| start + Duration::from_secs(secs);
    let mut lag = FeedLag::default();
    assert_eq!(lag.seen(10, 10, at(0)), Duration::ZERO);
    // A transaction that took stamp 11 stays open.
    assert_eq!(lag.seen(12, 10, at(5)), Duration::ZERO);
    assert_eq!(lag.seen(13, 10, at(10)), Duration::from_secs(5));
    assert_eq!(lag.seen(14, 10, at(15)), Duration::from_secs(10));
    // It ended; another holds stamp 14.
    assert_eq!(lag.seen(15, 13, at(20)), Duration::from_secs(5));
    assert_eq!(lag.seen(16, 16, at(25)), Duration::ZERO);
    assert!(lag.taken.is_empty());
}

#[test]
fn every_kind_of_waiting_work_is_asked_for_once() {
    for (n, kind) in Backlog::ALL.into_iter().enumerate() {
        assert_eq!(kind.index(), n);
        let (table, filter) = kind.rows(0);
        for cond in &filter {
            let named = format!("{cond:?}");
            let known = table.def().columns.iter().any(|c| named.contains(c.name));
            assert!(known, "{named} of {}", table.def().name);
        }
    }
}
