use super::*;
use crate::source::ProviderKey;

fn peer(n: u8) -> SourceKind {
    SourceKind::Peer(ProviderKey {
        endpoint: format!("{n:064x}"),
        instance: format!("node{n}/i"),
    })
}

#[test]
fn one_remote_source_is_single() {
    let plan = built_in(&[SourceKind::ObjectStorage], true, false).unwrap();
    assert_eq!(plan.mode, PlanMode::Single);
    assert_eq!(plan.primary, 0);
    assert!(plan.secondaries.is_empty());
    assert_eq!(plan.max_active_attempts, 1);
    assert_eq!(plan.max_total_attempts, 8);
    assert_eq!(plan.reserved_failover_attempts, 0);
    assert!(!plan.adaptive);
    assert_eq!(plan.hedge_delay, Duration::ZERO);
    assert_eq!(plan.loser_disposal, LoserDisposal::Auto);
    assert!(built_in(&[], true, false).is_none());
}

#[test]
fn a_foreground_read_races_the_origin_and_a_peer() {
    let sources = [peer(1), SourceKind::ObjectStorage, peer(2)];
    let plan = built_in(&sources, true, false).unwrap();
    assert_eq!(plan.mode, PlanMode::Race);
    assert_eq!(plan.primary, 1);
    assert_eq!(plan.secondaries, vec![0, 2]);
    assert_eq!(plan.max_active_attempts, 2);
    assert_eq!(plan.reserved_failover_attempts, 1);
    assert!(plan.adaptive);
    assert_eq!(plan.order(), vec![1, 0, 2]);
    assert!(plan.optional_allowed(6) && !plan.optional_allowed(7));
    assert!(plan.failover_allowed(7) && !plan.failover_allowed(8));
}

#[test]
fn a_background_read_is_ordered_and_may_lead_with_a_peer() {
    let sources = [SourceKind::ObjectStorage, peer(1), peer(2)];
    let plan = built_in(&sources, false, false).unwrap();
    assert_eq!(plan.mode, PlanMode::Ordered);
    assert_eq!(plan.order(), vec![0, 1, 2]);
    assert!(!plan.adaptive);
    let peer_first = built_in(&sources, false, true).unwrap();
    assert_eq!(peer_first.order(), vec![1, 2, 0]);
    // A foreground read keeps the origin primary.
    assert_eq!(built_in(&sources, true, true).unwrap().primary, 0);
}

#[test]
fn peers_are_one_per_provider_and_at_most_thirty_one() {
    let mut sources = vec![SourceKind::ObjectStorage, peer(1), peer(1)];
    for n in 2..60 {
        sources.push(peer(n));
    }
    let plan = built_in(&sources, true, false).unwrap();
    assert_eq!(plan.secondaries.len(), MAX_SECONDARIES);
    assert!(
        !plan.secondaries.contains(&2),
        "the second source of provider 1"
    );
    // With no origin, the first peer is primary.
    let peers_only = built_in(&[peer(1), peer(2)], true, false).unwrap();
    assert_eq!(peers_only.primary, 0);
    assert_eq!(peers_only.secondaries, vec![1]);
}
