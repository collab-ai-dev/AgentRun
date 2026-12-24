use agentrun_metrics::{Registry, TextEncoder};

use super::*;

fn profile(tenant: &str, id: &str, count: u32, frozen: u32) -> StoreWarmProfile {
    StoreWarmProfile {
        tenant_id: tenant.to_owned(),
        id: id.to_owned(),
        count,
        frozen_count: Some(frozen),
        ..StoreWarmProfile::default()
    }
}

fn want(owners: &[usize], frozen: bool) -> Want {
    Want {
        frozen,
        owners: owners.to_vec(),
        ..Want::default()
    }
}

/// Ready, being built and the backoff in seconds, of each profile.
fn shown(rows: &Rows<'_>) -> Vec<Option<(u64, u64, u64)>> {
    let held = rows.held.iter();
    held.map(|held| held.map(|h| (h.ready, h.creating, h.backoff.as_secs())))
        .collect()
}

#[test]
fn a_shared_key_s_stock_is_counted_once_and_its_shortage_shows() {
    let own = [
        profile("tenant01", "a", 2, 0),
        profile("tenant01", "b", 3, 0),
    ];
    let own: Vec<&StoreWarmProfile> = own.iter().collect();
    let share = |ready, creating| {
        let mut rows = Rows::of(&own);
        rows.share(&want(&[0, 1], false), ready, creating, Duration::ZERO);
        shown(&rows)
    };
    assert_eq!(share(5, 0), [Some((2, 0, 0)), Some((3, 0, 0))]);
    assert_eq!(share(1, 2), [Some((1, 1, 0)), Some((0, 1, 0))]);
    assert_eq!(share(3, 0), [Some((2, 0, 0)), Some((1, 0, 0))]);
    // What nobody asks for is there all the same.
    assert_eq!(share(9, 1), [Some((2, 0, 0)), Some((7, 1, 0))]);
}

#[test]
fn a_profile_has_what_its_running_and_its_frozen_key_have() {
    let own = [
        profile("tenant01", "a", 5, 2),
        profile("tenant01", "b", 1, 0),
    ];
    let own: Vec<&StoreWarmProfile> = own.iter().collect();
    let mut rows = Rows::of(&own);
    rows.share(&want(&[0], false), 3, 0, Duration::from_secs(4));
    rows.share(&want(&[0], true), 1, 1, Duration::from_secs(20));
    // The other one names no key: nothing is said of its stock.
    assert_eq!(shown(&rows), [Some((4, 1, 20)), None]);
}

#[test]
fn past_the_bound_the_rest_is_one_more() {
    let at_bound = |n: usize| -> Vec<StoreWarmProfile> {
        (0..n)
            .map(|i| profile("tenant01", &format!("p{i:04}"), 2, 0))
            .collect()
    };
    for (n, named, others) in [
        (NAMED_MAX, 255, 0),
        (NAMED_MAX + 1, 255, 1),
        (900, 255, 645),
    ] {
        let own = at_bound(n);
        let own: Vec<&StoreWarmProfile> = own.iter().collect();
        let mut rows = Rows::of(&own);
        for at in 0..n {
            rows.share(
                &want(&[at], false),
                1,
                1,
                Duration::from_secs(at as u64 % 60),
            );
        }
        let series = rows.series();
        let all = series.stock.len() + series.target.len() + series.backoff.len();
        assert_eq!(all, (named + others.min(1)) * PER_PROFILE);
        assert!(all <= SERIES_MAX, "{n} profiles have {all} series");
        let other: Vec<(&str, i64)> = (series.stock.iter().chain(&series.target))
            .filter(|s| (s.tenant.as_str(), s.profile.as_str()) == (OTHER, OTHER))
            .map(|s| (s.state, s.value))
            .collect();
        let others = others as i64;
        let sums = [("ready", others), ("creating", others), ("", 2 * others)];
        assert_eq!(other, sums[..other.len()]);
        assert_eq!(other.is_empty(), others == 0);
        // The waits of the others do not add up: the longest is shown.
        let longest = series.backoff.iter().find(|s| s.tenant == OTHER);
        assert_eq!(longest.is_some(), others > 0);
        if others > 1 {
            assert_eq!(longest.unwrap().value, 59_000_000_000);
        }
    }
}

#[test]
fn a_scrape_reads_each_series_with_its_labels() {
    static STOCK: ProfileGauge<true> =
        ProfileGauge::new(Descriptor::new("agentrun_gauge_test_stock", "Stock."));
    static WAIT: ProfileGauge<false> =
        ProfileGauge::new(Descriptor::new("agentrun_gauge_test_wait_seconds", "Wait."));
    let registry = Registry::new();
    assert!(registry.register(&STOCK) && registry.register(&WAIT));
    let own = [profile("tenant01", "a\"b", 2, 0)];
    let own: Vec<&StoreWarmProfile> = own.iter().collect();
    let mut rows = Rows::of(&own);
    rows.share(&want(&[0], false), 1, 0, Duration::from_millis(1_500));
    let series = rows.series();
    STOCK.replace(series.stock);
    WAIT.replace(series.backoff);
    let lines = || -> Vec<String> {
        let text = TextEncoder::encode_to_string(&registry);
        let own = text
            .lines()
            .filter(|line| line.starts_with("agentrun_gauge_test"));
        own.map(str::to_owned).collect()
    };
    let of = r#"tenant="tenant01",profile="a\"b""#;
    assert_eq!(
        lines(),
        [
            format!(r#"agentrun_gauge_test_stock{{{of},state="ready"}} 1"#),
            format!(r#"agentrun_gauge_test_stock{{{of},state="creating"}} 0"#),
            format!("agentrun_gauge_test_wait_seconds{{{of}}} 1.5"),
        ]
    );
    STOCK.replace(Vec::new());
    WAIT.replace(Vec::new());
    assert!(lines().is_empty());
}
