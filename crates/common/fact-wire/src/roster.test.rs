use super::*;
use crate::test_support::tenant;

fn tag() -> NodeTag {
    NodeTag::parse("node0001").unwrap()
}

fn wire_entry(key: u8, ordinal: u32, seq: u64) -> facts::RosterEntry {
    facts::RosterEntry {
        sandbox_key: vec![key; 16],
        tenant_ordinal: ordinal,
        execution: vec![key; 16],
        state: facts::SandboxState::Running as i32,
        expires_at_bucket: 1_767_226_200,
        node_tag: String::new(),
        tenancy: 1,
        seq,
    }
}

fn hash_of(entry: &facts::RosterEntry, tenant_id: TenantId) -> u128 {
    CanonicalRosterEntry {
        sandbox_key: u128::from_be_bytes(entry.sandbox_key.clone().try_into().unwrap()),
        tenant: tenant_id,
        execution: if entry.execution.is_empty() {
            [0; 16]
        } else {
            entry.execution.clone().try_into().unwrap()
        },
        tenancy: entry.tenancy,
        roster_seq: entry.seq,
        state: entry.state as u8,
        expiry_bucket: entry.expires_at_bucket,
        birth_tag: tag(),
    }
    .hash()
}

fn delta(
    from: u64,
    to: u64,
    reset: bool,
    upserts: Vec<facts::RosterEntry>,
    removed: Vec<u8>,
    digest: SetDigest,
) -> facts::RosterDelta {
    facts::RosterDelta {
        from_seq: from,
        to_seq: to,
        reset,
        upserts,
        removed: removed.into_iter().map(|key| vec![key; 16]).collect(),
        tenants: vec![facts::TenantDictEntry {
            ordinal: 0,
            tenant_id: tenant(0).to_string(),
        }],
        count: digest.count,
        digest: digest.sum_bytes().to_vec(),
    }
}

fn digest_of(entries: &[&facts::RosterEntry]) -> SetDigest {
    let mut digest = SetDigest::default();
    for entry in entries {
        digest.insert(hash_of(entry, tenant(0)));
    }
    digest
}

fn reset_view() -> (RosterView, TenantDictionary) {
    let mut view = RosterView::new(tag());
    let mut tenants = TenantDictionary::tenants();
    let a = wire_entry(1, 0, 3);
    let b = wire_entry(2, 0, 4);
    let outcome = view
        .apply(
            &delta(
                0,
                4,
                true,
                vec![a.clone(), b.clone()],
                Vec::new(),
                digest_of(&[&a, &b]),
            ),
            &mut tenants,
        )
        .unwrap();
    assert!(matches!(outcome, RosterOutcome::Reset { .. }));
    (view, tenants)
}

#[test]
fn a_reset_replaces_the_set_and_reports_every_entry_removed() {
    let (mut view, mut tenants) = reset_view();
    assert!(view.is_initialized());
    assert_eq!(view.cursor(), 4);
    assert_eq!(view.len(), 2);
    let c = wire_entry(3, 0, 9);
    let outcome = view
        .apply(
            &delta(0, 9, true, vec![c.clone()], Vec::new(), digest_of(&[&c])),
            &mut tenants,
        )
        .unwrap();
    let RosterOutcome::Reset { removed, upserted } = outcome else {
        panic!("not a reset");
    };
    assert_eq!(removed.len(), 2);
    assert_eq!(upserted.len(), 1);
    assert_eq!(view.digest(), digest_of(&[&c]));
    assert_eq!(view.tenant_counts().get(&tenant(0)), Some(&1));
}

#[test]
fn a_reset_never_moves_the_view_back() {
    let (mut view, mut tenants) = reset_view();
    let c = wire_entry(3, 0, 2);
    assert!(matches!(
        view.apply(
            &delta(0, 4, true, vec![c.clone()], Vec::new(), digest_of(&[&c])),
            &mut tenants
        )
        .unwrap(),
        RosterOutcome::Ignored(_)
    ));
    assert_eq!(view.len(), 2);
}

#[test]
fn an_incremental_delta_applies_at_the_cursor() {
    let (mut view, mut tenants) = reset_view();
    let a = wire_entry(1, 0, 3);
    let b2 = facts::RosterEntry {
        state: facts::SandboxState::Paused as i32,
        execution: Vec::new(),
        seq: 6,
        ..wire_entry(2, 0, 6)
    };
    let c = wire_entry(3, 0, 6);
    let mut expected = SetDigest::default();
    expected.insert(hash_of(&b2, tenant(0)));
    expected.insert(hash_of(&c, tenant(0)));
    let outcome = view
        .apply(
            &delta(4, 6, false, vec![b2, c], vec![1], expected),
            &mut tenants,
        )
        .unwrap();
    let RosterOutcome::Applied { upserted, removed } = outcome else {
        panic!("not applied: {outcome:?}");
    };
    assert_eq!(upserted.len(), 2);
    assert_eq!(removed, vec![u128::from_be_bytes([1; 16])]);
    assert_eq!(view.cursor(), 6);
    assert_eq!(view.digest(), expected);
    let _ = a;
}

#[test]
fn gaps_duplicates_and_mismatches_leave_the_view_alone() {
    let mut empty = RosterView::new(tag());
    let mut tenants = TenantDictionary::tenants();
    assert!(matches!(
        empty
            .apply(
                &delta(0, 1, false, Vec::new(), Vec::new(), SetDigest::default()),
                &mut tenants
            )
            .unwrap(),
        RosterOutcome::Gap(_)
    ));
    let (mut view, mut tenants) = reset_view();
    let before = view.clone();
    let digest = view.digest();
    for (from, to, expected) in [(5, 7, "gap"), (4, 4, "gap"), (3, 7, "ignored")] {
        let outcome = view
            .apply(
                &delta(from, to, false, Vec::new(), Vec::new(), digest),
                &mut tenants,
            )
            .unwrap();
        match expected {
            "gap" => assert!(matches!(outcome, RosterOutcome::Gap(_)), "{from}..{to}"),
            _ => assert!(matches!(outcome, RosterOutcome::Ignored(_)), "{from}..{to}"),
        }
    }
    let wrong = SetDigest {
        count: 2,
        sum: digest.sum.wrapping_add(1),
    };
    assert_eq!(
        view.apply(
            &delta(4, 5, false, Vec::new(), Vec::new(), wrong),
            &mut tenants
        )
        .unwrap(),
        RosterOutcome::DigestMismatch
    );
    assert_eq!(view, before);
}

#[test]
fn malformed_entries_are_refused() {
    let (mut view, mut tenants) = reset_view();
    let digest = view.digest();
    for bad in [
        facts::RosterEntry {
            sandbox_key: vec![1; 15],
            ..wire_entry(5, 0, 5)
        },
        facts::RosterEntry {
            state: 12,
            ..wire_entry(5, 0, 5)
        },
        facts::RosterEntry {
            tenant_ordinal: 7,
            ..wire_entry(5, 0, 5)
        },
        facts::RosterEntry {
            execution: vec![1; 3],
            ..wire_entry(5, 0, 5)
        },
    ] {
        assert!(
            view.apply(
                &delta(4, 5, false, vec![bad], Vec::new(), digest),
                &mut tenants
            )
            .is_err()
        );
    }
}

#[test]
fn another_birth_tag_is_kept_in_the_canonical_bytes() {
    let mut view = RosterView::new(tag());
    let mut tenants = TenantDictionary::tenants();
    let foreign = facts::RosterEntry {
        node_tag: "node0002".to_owned(),
        ..wire_entry(1, 0, 1)
    };
    let mut canonical = CanonicalRosterEntry {
        sandbox_key: u128::from_be_bytes([1; 16]),
        tenant: tenant(0),
        execution: [1; 16],
        tenancy: 1,
        roster_seq: 1,
        state: 3,
        expiry_bucket: 1_767_226_200,
        birth_tag: NodeTag::parse("node0002").unwrap(),
    };
    let mut digest = SetDigest::default();
    digest.insert(canonical.hash());
    view.apply(
        &delta(0, 1, true, vec![foreign], Vec::new(), digest),
        &mut tenants,
    )
    .unwrap();
    let entry = view.entries().next().unwrap();
    assert!(!entry.own_tag);
    canonical.birth_tag = tag();
    assert_ne!(entry.hash(), canonical.hash());
}
