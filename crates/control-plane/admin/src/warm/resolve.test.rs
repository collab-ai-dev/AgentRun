use std::sync::Arc;

use agentrun_internal_api::models::{BootStart, WarmSource};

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
    asked_with(sources, profiles, (held, 0), at)
}

/// The same, where the controller made `made` more of `k` that no node has reported yet.
fn asked_with(
    sources: &Sources,
    profiles: &[StoreWarmProfile],
    (held, made): (u64, u64),
    at: u64,
) -> Vec<String> {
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
    let questions = sources.questions(&of, &table, |_, _| made, now, TTL, 1);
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
fn tenants_asked_about_together_come_due_apart() {
    let life = |tenant: &str| TTL + jitter(tenant, TTL);
    let lives: BTreeSet<_> = (0..200).map(|i| life(&format!("tenant{i:03}"))).collect();
    assert!(lives.len() > 20, "{}", lives.len());
    let bounds = Duration::from_secs(60)..=Duration::from_secs(90);
    assert!(lives.iter().all(|life| bounds.contains(life)));
    assert_eq!(life("tenant007"), life("tenant007"));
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

/// Within the lifetime of what its source named, a profile is asked about again where that may no
/// longer be so.
#[test]
fn a_profile_that_was_edited_or_whose_stock_is_short_is_asked_about_at_once() {
    let mut sources = Sources::default();
    let settled = profile("a", "p", 2);
    sources.answered(&settled, ready("k"), Duration::ZERO);
    let is_asked = |profile: &StoreWarmProfile, stock: (u64, u64)| {
        let profiles = std::slice::from_ref(profile);
        !asked_with(&sources, profiles, stock, 1).is_empty()
    };
    assert!(!is_asked(&settled, (2, 0)));
    let source = |template: &str| {
        WarmSource::BootStart(BootStart {
            template: template.to_owned(),
            ..BootStart::default()
        })
    };
    type Edit = fn(&mut StoreWarmProfile);
    let edits: [(&str, Edit); 4] = [
        ("its count", |p| p.count = 1),
        ("its frozen count", |p| p.frozen_count = Some(1)),
        ("its network", |p| p.network = Some(Default::default())),
        ("deleted and made again", |p| p.created_at = 7),
    ];
    for (what, edit) in edits {
        let mut edited = settled.clone();
        edit(&mut edited);
        assert!(is_asked(&edited, (2, 0)), "{what}");
    }
    let mut edited = settled.clone();
    edited.source = source("another");
    assert!(is_asked(&edited, (2, 0)), "its source");
    // Its stock: gone, short, and made by this controller where no node has said so yet.
    for (stock, asks) in [((0, 0), true), ((1, 0), true), ((0, 2), false)] {
        assert_eq!(is_asked(&settled, stock), asks, "{stock:?}");
    }
}

#[test]
fn an_answer_is_a_key_or_a_refusal_with_its_reason_or_nothing() {
    let mut sources = Sources::default();
    let p = profile("a", "p", 1);
    let own = [(0, &p)];
    let of = |state, key: Option<&str>| {
        Ok(WarmResolution {
            state,
            key: key.map(str::to_owned),
            message: "why".to_owned(),
        })
    };
    use WarmResolutionState as State;
    let refused = |state| Named::Refused(state, "why".to_owned());
    let cases = [
        (of(State::Ready, Some("k")), Named::Key { moved: false }),
        (of(State::Ready, None), Named::Silent),
        (Err(unanswered()), Named::Silent),
        (
            of(State::SnapshotNotReady, None),
            refused(State::SnapshotNotReady),
        ),
        (
            of(State::SnapshotNotRestorable, None),
            refused(State::SnapshotNotRestorable),
        ),
        (
            of(State::TemplateUnavailable, None),
            refused(State::TemplateUnavailable),
        ),
    ];
    for (answer, named) in cases {
        assert_eq!(sources.answered(&p, answer, Duration::ZERO), named);
        let is_key = matches!(named, Named::Key { .. });
        assert_eq!(sources.wants(&own).attributable(), is_key, "{named:?}");
    }
}
