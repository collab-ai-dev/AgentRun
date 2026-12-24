use std::sync::Arc;

use super::*;
use crate::testkit::{unanswered, view, warm};

const TTL: Duration = Duration::from_secs(60);

fn profile(tenant: &str, id: &str, count: u32) -> StoreWarmProfile {
    StoreWarmProfile {
        tenant_id: tenant.to_owned(),
        id: id.to_owned(),
        count,
        ..StoreWarmProfile::default()
    }
}

fn ready(key: &str) -> CallResult<WarmResolution> {
    Ok(WarmResolution {
        state: WarmResolutionState::Ready,
        key: Some(key.to_owned()),
        message: String::new(),
    })
}

fn not_ready() -> CallResult<WarmResolution> {
    Ok(WarmResolution {
        state: WarmResolutionState::SnapshotNotReady,
        key: None,
        message: "not yet".to_owned(),
    })
}

/// The tenants asked about, `at` seconds after the start, where every node holds `held` of `k`.
fn asked(sources: &Sources, profiles: &[StoreWarmProfile], held: u64, at: u64) -> Vec<String> {
    let mut node = view("n1", 1, 0);
    let tenants: BTreeSet<&str> = profiles.iter().map(|p| p.tenant_id.as_str()).collect();
    let stock = tenants.iter().map(|t| warm(t, "k", held, 0, None));
    node.warm = Arc::new(stock.collect());
    let views = [node];
    let table = StockTable::build(&views, 0);
    let mut of: BTreeMap<&str, Vec<(usize, &StoreWarmProfile)>> = BTreeMap::new();
    for (at, profile) in profiles.iter().enumerate() {
        of.entry(&profile.tenant_id)
            .or_default()
            .push((at, profile));
    }
    let now = Duration::from_secs(at);
    let questions = sources.questions(&of, &table, |_, _| 0, now, TTL, 1);
    let name = |q: &Question<'_>| format!("{}/{}", q.profile.tenant_id, q.profile.id);
    questions.iter().map(name).collect()
}

#[test]
fn jitter_stays_within_half_the_ttl() {
    assert!(jitter("tenant01", TTL) <= TTL / 2);
    assert_eq!(jitter("tenant01", TTL), jitter("tenant01", TTL));
    assert_eq!(jitter("x", Duration::ZERO), Duration::ZERO);
}

#[test]
fn a_tenant_is_asked_about_whole_or_not_at_all() {
    let mut sources = Sources::default();
    let mut profiles = vec![
        profile("a", "p1", 1),
        profile("a", "p2", 1),
        profile("b", "p1", 2),
    ];
    assert_eq!(asked(&sources, &profiles, 2, 0), ["a/p1", "a/p2", "b/p1"]);
    for profile in &profiles {
        let named = sources.answered(profile, ready("k"), Duration::ZERO);
        assert_eq!(named, Named::Key { moved: false });
    }
    assert!(asked(&sources, &profiles, 2, 59).is_empty());
    assert_eq!(asked(&sources, &profiles, 2, 91).len(), 3, "too old");
    // Two profiles share the key, which holds enough for one of them alone.
    assert_eq!(asked(&sources, &profiles, 1, 1), ["a/p1", "a/p2", "b/p1"]);
    // One profile of a tenant changes: all of its tenant are asked about, and nobody else.
    profiles[1].count = 0;
    assert_eq!(
        asked(&sources, &profiles, 2, 1),
        Vec::<String>::new(),
        "it wants none"
    );
    profiles[0].network = Some(Default::default());
    profiles[1].count = 1;
    assert_eq!(asked(&sources, &profiles, 2, 1), ["a/p1", "a/p2"]);
}

#[test]
fn a_failure_record_does_not_throw_the_key_away() {
    let mut sources = Sources::default();
    let mut profiles = vec![profile("a", "p1", 1)];
    sources.answered(&profiles[0], ready("k"), Duration::ZERO);
    profiles[0].updated_at = 9;
    profiles[0].last_failure = Some(Default::default());
    assert!(asked(&sources, &profiles, 1, 1).is_empty());
}

#[test]
fn a_key_that_moved_is_asked_about_again_and_a_refusal_names_none() {
    let mut sources = Sources::default();
    let profiles = [profile("a", "p1", 1)];
    sources.answered(&profiles[0], ready("old"), Duration::ZERO);
    let moved = sources.answered(&profiles[0], ready("k"), Duration::ZERO);
    assert_eq!(moved, Named::Key { moved: true });
    assert_eq!(asked(&sources, &profiles, 1, 1), ["a/p1"]);
    sources.answered(&profiles[0], ready("k"), Duration::ZERO);
    assert!(asked(&sources, &profiles, 1, 1).is_empty());
    let own = [(0, &profiles[0])];
    assert!(sources.wants(&own).attributable());
    for answer in [not_ready(), Err(unanswered())] {
        sources.answered(&profiles[0], ready("k"), Duration::ZERO);
        sources.answered(&profiles[0], answer, Duration::ZERO);
        assert!(!sources.wants(&own).attributable());
        assert_eq!(sources.wants(&own).unresolved, 1);
        assert_eq!(asked(&sources, &profiles, 1, 1), ["a/p1"]);
    }
}

#[test]
fn a_round_goes_on_behind_the_tenant_asked_last() {
    let mut sources = Sources::default();
    let profiles = ["a", "b", "c"].map(|tenant| profile(tenant, "p", 1));
    sources.answered(&profiles[1], not_ready(), Duration::ZERO);
    assert_eq!(asked(&sources, &profiles, 0, 0), ["c/p", "a/p", "b/p"]);
}
