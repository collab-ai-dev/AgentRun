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

fn key(n: u8) -> u128 {
    u128::from_be_bytes([n; 16])
}

fn keys(entries: &[RosterEntry]) -> Vec<u128> {
    entries.iter().map(|e| e.canonical.sandbox_key).collect()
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
fn a_reset_replaces_the_set_and_reports_what_the_node_holds_no_more() {
    let (mut view, mut tenants) = reset_view();
    assert!(view.is_initialized());
    assert_eq!(view.cursor(), 4);
    assert_eq!(view.len(), 2);
    // The first stays, with a newer sequence; the second is gone.
    let a = wire_entry(1, 0, 8);
    let c = wire_entry(3, 0, 9);
    let outcome = view
        .apply(
            &delta(
                0,
                9,
                true,
                vec![a.clone(), c.clone()],
                Vec::new(),
                digest_of(&[&a, &c]),
            ),
            &mut tenants,
        )
        .unwrap();
    let RosterOutcome::Reset { removed, upserted } = outcome else {
        panic!("not a reset");
    };
    assert_eq!(keys(&removed), [key(2)]);
    assert_eq!(
        removed[0].canonical.tenancy, 1,
        "a removal names its version"
    );
    assert_eq!(keys(&upserted), [key(1), key(3)]);
    assert_eq!(view.digest(), digest_of(&[&a, &c]));
    assert_eq!(view.len(), 2);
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
    assert_eq!(keys(&removed), [key(1)]);
    assert_eq!(
        removed[0].sandbox(),
        SandboxId::new(tenant(0), key(1), tag())
    );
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
        facts::RosterEntry {
            state: 0,
            ..wire_entry(5, 0, 5)
        },
        facts::RosterEntry {
            state: 15,
            ..wire_entry(5, 0, 5)
        },
        facts::RosterEntry {
            node_tag: "NODE0002".to_owned(),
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

/// Applies `upserts` and removals to `view` as its node would state them.
fn change(
    view: &mut RosterView,
    tenants: &mut TenantDictionary,
    upserts: Vec<facts::RosterEntry>,
    removed: Vec<u8>,
) -> RosterOutcome {
    let own = |ordinal: u32| tenant(ordinal as usize);
    let mut digest = view.digest();
    for wire in &upserts {
        let hash = hash_of(wire, own(wire.tenant_ordinal));
        let key = u128::from_be_bytes(wire.sandbox_key.clone().try_into().unwrap());
        match view.entries().find(|e| e.canonical.sandbox_key == key) {
            Some(old) => digest.replace(old.hash(), hash),
            None => digest.insert(hash),
        }
    }
    for n in &removed {
        let old = view.entries().find(|e| e.canonical.sandbox_key == key(*n));
        digest.remove(old.unwrap().hash());
    }
    let at = view.cursor();
    let mut wire = delta(at, at + 1, false, upserts, removed, digest);
    wire.tenants = (0..3)
        .map(|ordinal| facts::TenantDictEntry {
            ordinal,
            tenant_id: own(ordinal).to_string(),
        })
        .collect();
    view.apply(&wire, tenants).unwrap()
}

#[test]
fn a_snapshot_stays_and_shares_the_shards_a_change_leaves() {
    let (mut view, mut tenants) = reset_view();
    let before = view.snapshot();
    change(&mut view, &mut tenants, vec![wire_entry(3, 0, 5)], vec![1]);
    let after = view.snapshot();
    let held = |s: &RosterSnapshot| {
        let mut keys: Vec<u128> = s.iter().map(|e| e.canonical.sandbox_key).collect();
        keys.sort_unstable();
        keys
    };
    assert_eq!(held(&before), [key(1), key(2)]);
    assert_eq!((held(&after), after.len()), (vec![key(2), key(3)], 2));
    // The low four bits of a key choose its shard: 1 and 3 changed, 2 did not.
    for (shard, shared) in [(1, false), (3, false), (2, true), (9, true)] {
        assert_eq!(
            Arc::ptr_eq(&before.shards[shard], &after.shards[shard]),
            shared,
            "shard {shard}"
        );
    }
    assert!(Arc::ptr_eq(&before.tenants, &after.tenants));
}

#[test]
fn a_sandbox_is_found_by_its_whole_id() {
    let (view, _) = reset_view();
    let snapshot = view.snapshot();
    let own = SandboxId::new(tenant(0), key(1), tag());
    assert_eq!(snapshot.get(&own).unwrap().sandbox(), own);
    let other = NodeTag::parse("node0002").unwrap();
    for id in [
        SandboxId::new(tenant(1), key(1), tag()),
        SandboxId::new(tenant(0), key(1), other),
        SandboxId::new(tenant(0), key(5), tag()),
    ] {
        assert!(snapshot.get(&id).is_none());
    }
}

#[test]
fn the_tenants_of_a_roster_are_known_without_a_walk() {
    let (mut view, mut tenants) = reset_view();
    let stock = |n: u8, ordinal: u32, seq: u64| facts::RosterEntry {
        state: i32::from(STOCK_STATE),
        ..wire_entry(n, ordinal, seq)
    };
    let holds = |view: &RosterView, n: usize| {
        let s = view.snapshot();
        (s.holds(&tenant(n)), s.holds_beyond_stock(&tenant(n)))
    };
    assert_eq!(holds(&view, 0), (true, true));
    assert_eq!(holds(&view, 1), (false, false));

    change(&mut view, &mut tenants, vec![stock(3, 1, 5)], vec![]);
    assert_eq!(holds(&view, 1), (true, false), "idle stock is no sandbox");
    // Taken: the same entry in another state.
    change(&mut view, &mut tenants, vec![wire_entry(3, 1, 6)], vec![]);
    assert_eq!(holds(&view, 1), (true, true));
    let before = view.snapshot();
    // The only sandbox of a tenant changes: the tenant never leaves the shared set.
    change(&mut view, &mut tenants, vec![wire_entry(3, 1, 7)], vec![]);
    assert!(Arc::ptr_eq(
        &before.beyond_stock,
        &view.snapshot().beyond_stock
    ));
    change(&mut view, &mut tenants, vec![], vec![1]);
    assert_eq!(holds(&view, 0), (true, true), "one of two is left");
    change(&mut view, &mut tenants, vec![], vec![2, 3]);
    assert_eq!(
        (holds(&view, 0), holds(&view, 1)),
        ((false, false), (false, false))
    );
    assert!(view.is_empty() && view.held.is_empty());
}

#[test]
fn a_reset_that_names_a_key_twice_is_refused() {
    let mut view = RosterView::new(tag());
    let mut tenants = TenantDictionary::tenants();
    let a = wire_entry(1, 0, 1);
    let twice = delta(
        0,
        1,
        true,
        vec![a.clone(), a.clone()],
        Vec::new(),
        digest_of(&[&a]),
    );
    assert!(view.apply(&twice, &mut tenants).is_err());
    assert!(!view.is_initialized());
}

#[test]
fn a_key_named_twice_is_refused_and_an_absent_one_changes_nothing() {
    let (view, mut tenants) = reset_view();
    let c = wire_entry(3, 0, 5);
    let mut with_c = view.digest();
    with_c.insert(hash_of(&c, tenant(0)));
    // A key the view never held leaves with no trace.
    let mut absent = view.clone();
    let outcome = absent
        .apply(
            &delta(4, 5, false, vec![c.clone()], vec![9], with_c),
            &mut tenants,
        )
        .unwrap();
    let RosterOutcome::Applied { upserted, removed } = outcome else {
        panic!("not applied: {outcome:?}");
    };
    assert_eq!((keys(&upserted), keys(&removed)), (vec![key(3)], vec![]));
    assert_eq!(absent.digest(), with_c);
    for (upserts, removed) in [
        (vec![c.clone(), c.clone()], Vec::new()),
        (vec![c.clone()], vec![3]),
        (Vec::new(), vec![1, 1]),
    ] {
        let mut twice = view.clone();
        assert!(
            twice
                .apply(&delta(4, 5, false, upserts, removed, with_c), &mut tenants)
                .is_err()
        );
        assert_eq!(twice, view);
    }
}

#[test]
fn the_first_reset_may_be_empty_and_a_wrong_one_opens_nothing() {
    let a = wire_entry(1, 0, 3);
    let right = digest_of(&[&a]);
    let wrong_count = SetDigest { count: 2, ..right };
    let wrong_sum = SetDigest {
        sum: right.sum ^ 1,
        ..right
    };
    for wrong in [wrong_count, wrong_sum, SetDigest::default()] {
        let mut view = RosterView::new(tag());
        let reset = delta(0, 3, true, vec![a.clone()], Vec::new(), wrong);
        assert_eq!(
            view.apply(&reset, &mut TenantDictionary::tenants())
                .unwrap(),
            RosterOutcome::DigestMismatch
        );
        assert!(!view.is_initialized() && view.is_empty());
    }
    let mut view = RosterView::new(tag());
    let mut empty = delta(0, 0, true, Vec::new(), Vec::new(), SetDigest::default());
    // A digest of another length is no digest.
    let short = facts::RosterDelta {
        digest: vec![0; 15],
        ..empty.clone()
    };
    assert!(
        view.apply(&short, &mut TenantDictionary::tenants())
            .is_err()
    );
    // A node that never held anything stands at sequence 0.
    empty.tenants.clear();
    assert!(matches!(
        view.apply(&empty, &mut TenantDictionary::tenants())
            .unwrap(),
        RosterOutcome::Reset { .. }
    ));
    assert!(view.is_initialized() && view.is_empty());
    assert_eq!(view.cursor(), 0);
}

#[test]
fn a_number_names_another_tenant_only_after_a_reset() {
    let (mut view, mut tenants) = reset_view();
    let mut renamed = delta(4, 5, false, Vec::new(), Vec::new(), view.digest());
    renamed.tenants[0].tenant_id = tenant(1).to_string();
    let before = view.clone();
    assert!(view.apply(&renamed, &mut tenants.clone()).is_err());
    assert_eq!(view, before);
    // The same number after a reset: the entries it carries are the other tenant's.
    let a = wire_entry(1, 0, 6);
    let mut digest = SetDigest::default();
    digest.insert(hash_of(&a, tenant(1)));
    let mut reset = delta(0, 6, true, vec![a], Vec::new(), digest);
    reset.tenants[0].tenant_id = tenant(1).to_string();
    let outcome = view.apply(&reset, &mut tenants).unwrap();
    let RosterOutcome::Reset { removed, .. } = outcome else {
        panic!("not a reset: {outcome:?}");
    };
    // Both entries of the first tenant are gone, the one whose key stands too.
    assert_eq!(removed.len(), 2);
    assert!(!view.snapshot().holds(&tenant(0)));
    assert!(view.snapshot().holds(&tenant(1)));
}

/// Random changes against a plain map: the view's entries, its digest and its two sets of tenants
/// are those of the map after each.
#[test]
fn a_view_follows_a_plain_map_through_random_changes() {
    let mut draw = 0x9e37_79b9_7f4a_7c15_u64;
    let mut below = |bound: u64| {
        draw ^= draw << 13;
        draw ^= draw >> 7;
        draw ^= draw << 17;
        draw % bound
    };
    let named = |mut change: facts::RosterDelta| {
        change.tenants = (0..3)
            .map(|n| facts::TenantDictEntry {
                ordinal: n,
                tenant_id: tenant(n as usize).to_string(),
            })
            .collect();
        change
    };
    let digest_of = |model: &BTreeMap<u8, facts::RosterEntry>| {
        let mut digest = SetDigest::default();
        for entry in model.values() {
            digest.insert(hash_of(entry, tenant(entry.tenant_ordinal as usize)));
        }
        digest
    };
    let states = [
        facts::SandboxState::Running,
        facts::SandboxState::Paused,
        facts::SandboxState::Warm,
    ];
    let mut view = RosterView::new(tag());
    let mut tenants = TenantDictionary::tenants();
    let mut model = BTreeMap::<u8, facts::RosterEntry>::new();
    let opening = delta(0, 1, true, Vec::new(), Vec::new(), SetDigest::default());
    view.apply(&named(opening), &mut tenants).unwrap();
    for seq in 2..600_u64 {
        let mut upserts = BTreeMap::new();
        for _ in 0..below(4) {
            let n = u8::try_from(below(24)).unwrap();
            let entry = facts::RosterEntry {
                state: states[usize::try_from(below(3)).unwrap()] as i32,
                ..wire_entry(n, u32::try_from(below(3)).unwrap(), seq)
            };
            upserts.insert(n, entry);
        }
        let mut removed = BTreeSet::new();
        for _ in 0..below(4) {
            let n = u8::try_from(below(24)).unwrap();
            if !upserts.contains_key(&n) {
                removed.insert(n);
            }
        }
        for n in &removed {
            model.remove(n);
        }
        model.extend(upserts.clone());
        let change = named(delta(
            seq - 1,
            seq,
            false,
            upserts.into_values().collect(),
            removed.into_iter().collect(),
            digest_of(&model),
        ));
        let outcome = view.apply(&change, &mut tenants).unwrap();
        assert!(
            matches!(outcome, RosterOutcome::Applied { .. }),
            "{seq}: {outcome:?}"
        );
        let mut held: Vec<u128> = view.entries().map(|e| e.canonical.sandbox_key).collect();
        held.sort_unstable();
        let want: Vec<u128> = model.keys().map(|n| key(*n)).collect();
        assert_eq!((held, view.len()), (want, model.len()), "{seq}");
        let snapshot = view.snapshot();
        for n in 0..3_u32 {
            let of = |with_stock: bool| {
                model.values().any(|entry| {
                    let stock = entry.state == facts::SandboxState::Warm as i32;
                    entry.tenant_ordinal == n && (with_stock || !stock)
                })
            };
            let tenant = tenant(n as usize);
            assert_eq!(
                (
                    snapshot.holds(&tenant),
                    snapshot.holds_beyond_stock(&tenant)
                ),
                (of(true), of(false)),
                "{seq}"
            );
        }
    }
}

#[test]
fn the_removal_of_an_absent_sandbox_copies_nothing() {
    let (mut view, mut tenants) = reset_view();
    let before = view.snapshot();
    let outcome = view
        .apply(
            &delta(4, 5, false, Vec::new(), vec![9], view.digest()),
            &mut tenants,
        )
        .unwrap();
    assert_eq!(
        outcome,
        RosterOutcome::Applied {
            upserted: Vec::new(),
            removed: Vec::new()
        }
    );
    let after = view.snapshot();
    assert!(
        before
            .shards
            .iter()
            .zip(&after.shards)
            .all(|(before, after)| Arc::ptr_eq(before, after))
    );
    assert!(Arc::ptr_eq(&before.tenants, &after.tenants));
}

#[test]
fn a_wrong_count_applies_nothing_whatever_the_sum() {
    let (mut view, mut tenants) = reset_view();
    let before = view.clone();
    let c = wire_entry(3, 0, 5);
    let mut right = view.digest();
    right.insert(hash_of(&c, tenant(0)));
    let alone = digest_of(&[&c]);
    for (reset, digest) in [(false, right), (true, alone)] {
        let sum_only = SetDigest {
            count: digest.count + 1,
            ..digest
        };
        let count_only = SetDigest {
            sum: digest.sum.wrapping_sub(1),
            ..digest
        };
        for wrong in [sum_only, count_only] {
            let from = if reset { 0 } else { 4 };
            let change = delta(from, 5, reset, vec![c.clone()], Vec::new(), wrong);
            assert_eq!(
                view.apply(&change, &mut tenants).unwrap(),
                RosterOutcome::DigestMismatch
            );
            assert_eq!(view, before, "the roster and its cursor stand");
        }
    }
}

#[test]
fn a_digest_of_another_length_is_no_digest_of_zero() {
    let mut view = RosterView::new(tag());
    for length in [0, 8, 15, 17] {
        let mut reset = delta(0, 1, true, Vec::new(), Vec::new(), SetDigest::default());
        reset.digest = vec![0; length];
        let error = view
            .apply(&reset, &mut TenantDictionary::tenants())
            .unwrap_err()
            .to_string();
        assert!(error.contains("a digest that is not 16 bytes"), "{error}");
        assert!(!view.is_initialized());
    }
}

#[test]
fn a_sandbox_born_here_travels_without_a_tag_and_one_that_came_with_its_own() {
    let other = NodeTag::parse("node0002").unwrap();
    let own = wire_entry(1, 0, 1);
    let came = facts::RosterEntry {
        node_tag: other.to_string(),
        ..wire_entry(2, 0, 1)
    };
    let mut digest = digest_of(&[&own]);
    digest.insert(
        CanonicalRosterEntry {
            sandbox_key: key(2),
            tenant: tenant(0),
            execution: [2; 16],
            tenancy: 1,
            roster_seq: 1,
            state: 3,
            expiry_bucket: 1_767_226_200,
            birth_tag: other,
        }
        .hash(),
    );
    let mut view = RosterView::new(tag());
    let reset = delta(0, 1, true, vec![own, came], Vec::new(), digest);
    let outcome = view.apply(&reset, &mut TenantDictionary::tenants());
    assert!(matches!(outcome, Ok(RosterOutcome::Reset { .. })));
    let mut held: Vec<SandboxId> = view.entries().map(RosterEntry::sandbox).collect();
    held.sort_unstable();
    assert_eq!(
        held,
        [
            SandboxId::new(tenant(0), key(1), tag()),
            SandboxId::new(tenant(0), key(2), other)
        ]
    );
}

/// The number of each state is a part of the contract between two versions of a node and its
/// readers: 12 is reserved and 14 the last.
#[test]
fn a_state_with_no_number_of_the_contract_ends_the_stream() {
    let (view, tenants) = reset_view();
    for state in -1..=99 {
        let wire = facts::RosterEntry {
            state,
            ..wire_entry(5, 0, 5)
        };
        let known = matches!(state, 1..=11 | 13 | 14);
        let read = entry(&wire, tag(), &tenants);
        assert_eq!(read.is_ok(), known, "{state}");
        if let Ok(read) = read {
            assert_eq!(i32::from(read.canonical.state), state);
        }
    }
    assert_eq!(view.len(), 2);
}
