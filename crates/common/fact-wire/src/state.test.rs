use super::*;
use crate::inventory::Inventory;
use crate::test_support::{
    self, MEMORY, SANDBOX, VCPU, full_report, held, occupancy, tenant, tenants_digest,
};

fn catalog() -> Arc<Catalog> {
    Inventory::decode(&test_support::inventory("node-a", 1), None)
        .unwrap()
        .catalog
}

fn applied(outcome: ReportOutcome) -> Changes {
    match outcome {
        ReportOutcome::Applied(changes) => changes,
        ReportOutcome::Gap(why) => panic!("gap: {why:?}"),
    }
}

/// The tenants whose holdings moved, with what each held before.
fn moved(before: &NodeState, after: &NodeState) -> Vec<(TenantId, Option<ResourceVector>)> {
    NodeState::moved_tenants(before, after)
        .map(|(tenant, was, _)| (*tenant, was.map(|was| was.to_vector().unwrap())))
        .collect()
}

fn change(state_seq: u64, base_seq: u64) -> facts::StateReport {
    facts::StateReport {
        state_seq,
        base_seq,
        beat_seq: state_seq,
        ..facts::StateReport::default()
    }
}

#[test]
fn a_full_report_replaces_the_state() {
    let catalog = catalog();
    let mut dictionaries = Dictionaries::default();
    let mut state = NodeState::new();
    let report = full_report(
        4,
        10,
        &[(0, tenant(0), &[(SANDBOX, 1), (VCPU, 2_000), (MEMORY, 16)])],
        &[(MEMORY, 8)],
    );
    let changes = applied(state.apply(&report, &catalog, &mut dictionaries).unwrap());
    assert!(changes.full);
    assert_eq!(moved(&NodeState::new(), &state), [(tenant(0), None)]);
    assert!(state.is_initialized());
    assert_eq!(state.state_seq(), 4);
    let totals = state.totals().unwrap();
    assert_eq!(totals.capacity_revision, 10);
    assert_eq!(
        totals.committed,
        held(&[(SANDBOX, 1), (VCPU, 2_000), (MEMORY, 16)])
    );
    assert_eq!(totals.offered, held(&[(MEMORY, 8)]));
    assert_eq!(
        state.tenant(&tenant(0)).unwrap(),
        held(&[(SANDBOX, 1), (VCPU, 2_000), (MEMORY, 16)])
    );
    assert_eq!(
        state.check(&held(&[(SANDBOX, 100), (VCPU, 64_000), (MEMORY, 256)])),
        None
    );
}

#[test]
fn a_change_report_moves_tenants_in_place() {
    let catalog = catalog();
    let mut dictionaries = Dictionaries::default();
    let mut state = NodeState::new();
    let t0: &[(u32, u64)] = &[(SANDBOX, 1), (MEMORY, 16)];
    let t1: &[(u32, u64)] = &[(SANDBOX, 2), (MEMORY, 32)];
    applied(
        state
            .apply(
                &full_report(1, 1, &[(0, tenant(0), t0), (1, tenant(1), t1)], &[]),
                &catalog,
                &mut dictionaries,
            )
            .unwrap(),
    );
    let t0_after = held(&[(SANDBOX, 2), (MEMORY, 48)]);
    let mut report = change(2, 1);
    report.tenants = Some(facts::TenantSection {
        upserts: vec![facts::TenantOccupancy {
            tenant_ordinal: 0,
            held: Some(occupancy(&[(SANDBOX, 2), (MEMORY, 48)])),
        }],
        removed: vec![1],
        digest: tenants_digest(&[(tenant(0), t0_after.clone())]),
    });
    let before = state.clone();
    let changes = applied(state.apply(&report, &catalog, &mut dictionaries).unwrap());
    assert!(!changes.full);
    assert_eq!(
        moved(&before, &state),
        [(tenant(0), Some(held(t0))), (tenant(1), Some(held(t1)))]
    );
    assert_eq!(state.tenant(&tenant(0)).unwrap(), t0_after);
    assert!(state.tenant(&tenant(1)).is_none());
    assert_eq!(state.state_seq(), 2);
}

#[test]
fn gaps_apply_nothing() {
    let catalog = catalog();
    let mut dictionaries = Dictionaries::default();
    let mut state = NodeState::new();
    // A change report before any full report.
    assert!(matches!(
        state
            .apply(&change(2, 1), &catalog, &mut dictionaries)
            .unwrap(),
        ReportOutcome::Gap(_)
    ));
    let t0: &[(u32, u64)] = &[(SANDBOX, 1)];
    applied(
        state
            .apply(
                &full_report(1, 1, &[(0, tenant(0), t0)], &[]),
                &catalog,
                &mut dictionaries,
            )
            .unwrap(),
    );
    let before = state.clone();
    // A base that is not the state held.
    assert!(matches!(
        state
            .apply(&change(3, 2), &catalog, &mut dictionaries)
            .unwrap(),
        ReportOutcome::Gap(_)
    ));
    // A digest that differs.
    let mut report = change(2, 1);
    report.tenants = Some(facts::TenantSection {
        upserts: vec![facts::TenantOccupancy {
            tenant_ordinal: 0,
            held: Some(occupancy(&[(SANDBOX, 5)])),
        }],
        removed: Vec::new(),
        digest: 7,
    });
    report.host = Some(test_support::host(true));
    assert!(matches!(
        state.apply(&report, &catalog, &mut dictionaries).unwrap(),
        ReportOutcome::Gap(_)
    ));
    // A removal of an entry not held.
    let mut report = change(2, 1);
    dictionaries.tenants.bind(5, tenant(2)).unwrap();
    report.tenants = Some(facts::TenantSection {
        upserts: Vec::new(),
        removed: vec![5],
        digest: 0,
    });
    assert!(matches!(
        state.apply(&report, &catalog, &mut dictionaries).unwrap(),
        ReportOutcome::Gap(_)
    ));
    assert_eq!(state, before);
}

#[test]
fn malformed_reports_end_the_stream() {
    let catalog = catalog();
    let mut dictionaries = Dictionaries::default();
    let mut state = NodeState::new();
    let mut report = full_report(1, 1, &[], &[]);
    report.tenants = Some(facts::TenantSection {
        upserts: vec![facts::TenantOccupancy {
            tenant_ordinal: 9,
            held: None,
        }],
        removed: Vec::new(),
        digest: 0,
    });
    // An ordinal the stream never bound.
    assert!(state.apply(&report, &catalog, &mut dictionaries).is_err());
    // An ordinal the catalog does not name.
    let mut report = full_report(1, 1, &[], &[]);
    report.totals.as_mut().unwrap().committed = Some(occupancy(&[(17, 1)]));
    assert!(state.apply(&report, &catalog, &mut dictionaries).is_err());
    // Ordinals that do not ascend.
    let mut report = full_report(1, 1, &[], &[]);
    report.totals.as_mut().unwrap().committed = Some(occupancy(&[(2, 1), (1, 1)]));
    assert!(state.apply(&report, &catalog, &mut dictionaries).is_err());
    // An unknown pressure.
    let mut report = full_report(1, 1, &[], &[]);
    report.host.as_mut().unwrap().pressure = 0;
    assert!(state.apply(&report, &catalog, &mut dictionaries).is_err());
    // A warm key reset in a change report.
    let mut report = change(2, 1);
    report.warm_keys_reset = true;
    assert!(state.apply(&report, &catalog, &mut dictionaries).is_err());
    // A tenant reset in one.
    let mut report = change(2, 1);
    report.tenants_reset = true;
    assert!(state.apply(&report, &catalog, &mut dictionaries).is_err());
}

#[test]
fn a_report_past_a_limit_is_refused_and_changes_nothing() {
    let catalog = catalog();
    let mut dictionaries = Dictionaries::default();
    let mut state = NodeState::new();
    applied(
        state
            .apply(&full_report(1, 1, &[], &[]), &catalog, &mut dictionaries)
            .unwrap(),
    );
    let holding = |n: usize| facts::TemplateHolding {
        template: format!("tenant01/base@{n}"),
        identity_digest: String::new(),
        ..facts::TemplateHolding::default()
    };
    let hash = |n: usize| super::holding(&holding(n)).hash;
    let holdings = |from: usize, to: usize, digest: u64| facts::HoldingsSection {
        upserts: (from..to).map(holding).collect(),
        removed: Vec::new(),
        revision: 1,
        digest: (from..to).fold(digest, |digest, n| digest.wrapping_add(hash(n))),
        cut: false,
    };
    // At the limit, then one more.
    let mut full = change(2, 1);
    full.holdings = Some(holdings(0, limits::TEMPLATES, 0));
    applied(state.apply(&full, &catalog, &mut dictionaries).unwrap());
    let before = state.clone();
    let digest = full.holdings.unwrap().digest;
    let mut more = change(3, 2);
    more.holdings = Some(holdings(limits::TEMPLATES, limits::TEMPLATES + 1, digest));
    assert!(state.apply(&more, &catalog, &mut dictionaries).is_err());
    assert_eq!(state, before);
    // A name no template has.
    let mut long = change(3, 2);
    long.holdings = Some(facts::HoldingsSection {
        upserts: vec![facts::TemplateHolding {
            template: "t".repeat(limits::NAME_BYTES + 1),
            ..facts::TemplateHolding::default()
        }],
        ..facts::HoldingsSection::default()
    });
    assert!(state.apply(&long, &catalog, &mut dictionaries).is_err());
    // The images it holds decoded.
    let image = |n: usize| facts::MemoryImage {
        checkpoint: format!("art1-t0a1b2c3-{n:032x}"),
        mapped: false,
    };
    let mut images = change(3, 2);
    images.images = Some(facts::MemoryImages {
        images: (0..=limits::IMAGES).map(image).collect(),
    });
    assert!(state.apply(&images, &catalog, &mut dictionaries).is_err());
    assert_eq!(state, before);
    images.images.as_mut().unwrap().images.pop();
    applied(state.apply(&images, &catalog, &mut dictionaries).unwrap());
}

#[test]
fn an_ordinal_names_another_tenant_only_after_a_full_report_said_so() {
    let catalog = catalog();
    let mut dictionaries = Dictionaries::default();
    let mut state = NodeState::new();
    let entries = [(MEMORY, 16)];
    let first = full_report(1, 1, &[(0, tenant(0), &entries)], &[]);
    state.apply(&first, &catalog, &mut dictionaries).unwrap();
    // The same ordinal, another tenant.
    let mut second = full_report(2, 1, &[(0, tenant(1), &entries)], &[]);
    assert!(state.apply(&second, &catalog, &mut dictionaries).is_err());
    second.tenants_reset = true;
    state.apply(&second, &catalog, &mut dictionaries).unwrap();
    assert_eq!(state.tenant(&tenant(1)).unwrap(), held(&entries));
    assert!(state.tenant(&tenant(0)).is_none());
}

#[test]
fn holdings_and_warm_stock_move_by_their_digests() {
    let catalog = catalog();
    let mut dictionaries = Dictionaries::default();
    let mut state = NodeState::new();
    let mut report = full_report(1, 1, &[], &[]);
    let holding = facts::TemplateHolding {
        template: "aaaaaaaa/base@1".to_owned(),
        identity_digest: "sha256:ab".to_owned(),
        head: true,
        realized: true,
        ..facts::TemplateHolding::default()
    };
    let readiness = crate::digest::readiness_byte(true, false, true, false, false, false);
    let holding_hash = crate::digest::holding_entry_hash("aaaaaaaa/base@1", "sha256:ab", readiness);
    report.holdings = Some(facts::HoldingsSection {
        revision: 3,
        upserts: vec![holding],
        removed: Vec::new(),
        digest: holding_hash,
        cut: false,
    });
    report.tenant_dict = vec![facts::TenantDictEntry {
        ordinal: 0,
        tenant_id: tenant(0).to_string(),
    }];
    report.warm_keys = vec![facts::WarmKeyDictEntry {
        ordinal: 0,
        key: "k1".to_owned(),
    }];
    report.warm = Some(facts::WarmSection {
        upserts: vec![facts::WarmStockEntry {
            tenant_ordinal: 0,
            key_ordinal: 0,
            ready: 2,
            creating: 1,
            oldest_ready_age_secs: Some(30),
        }],
        removed: Vec::new(),
        digest: test_support::warm_digest(&[("aaaaaaaa", "k1", 2, 1, Some(30))]),
    });
    report.warm_keys_reset = true;
    applied(state.apply(&report, &catalog, &mut dictionaries).unwrap());
    let holdings = state.holdings().unwrap();
    assert_eq!(holdings.revision, 3);
    assert!(
        holdings
            .templates
            .get("aaaaaaaa/base@1")
            .unwrap()
            .flags
            .realized
    );
    assert_eq!(state.warm().len(), 1);

    let mut report = change(2, 1);
    report.holdings = Some(facts::HoldingsSection {
        revision: 4,
        upserts: Vec::new(),
        removed: vec!["aaaaaaaa/base@1".to_owned()],
        digest: 0,
        cut: false,
    });
    report.warm = Some(facts::WarmSection {
        upserts: Vec::new(),
        removed: vec![facts::WarmStockRef {
            tenant_ordinal: 0,
            key_ordinal: 0,
        }],
        digest: 0,
    });
    // A digest that is not that of what is left applies nothing, and says which section it is.
    let before = state.clone();
    let mut wrong = [report.clone(), report.clone()];
    wrong[0].holdings.as_mut().unwrap().digest = 1;
    wrong[1].warm.as_mut().unwrap().digest = 1;
    for (report, section) in wrong.iter().zip(["holdings", "warm stock"]) {
        let ReportOutcome::Gap(Gap::Digest(why)) =
            state.apply(report, &catalog, &mut dictionaries).unwrap()
        else {
            panic!("a wrong digest of the {section} was taken")
        };
        assert_eq!(why, format!("the {section} digest differs"));
        assert_eq!(state, before);
    }
    applied(state.apply(&report, &catalog, &mut dictionaries).unwrap());
    assert!(state.holdings().unwrap().templates.is_empty());
    assert_eq!(state.holdings().unwrap().revision, 4);
    assert_eq!(state.warm().len(), 0);
}

#[test]
fn whole_sections_replace_and_absent_ones_stay() {
    let catalog = catalog();
    let mut dictionaries = Dictionaries::default();
    let mut state = NodeState::new();
    let mut report = full_report(1, 1, &[], &[]);
    report.mounts = Some(facts::MountsSection { counts: vec![3] });
    report.counts = Some(facts::SandboxCounts {
        running: 4,
        paused: 1,
        inflight: 2,
    });
    report.images = Some(facts::MemoryImages {
        images: vec![facts::MemoryImage {
            checkpoint: "art1-aaaaaaaa-0190f5a87c3e7d4a9b2c1234567890ab".to_owned(),
            mapped: true,
        }],
    });
    applied(state.apply(&report, &catalog, &mut dictionaries).unwrap());
    assert_eq!(state.mounts(), Some(&[3][..]));
    assert_eq!(state.counts().unwrap().running, 4);
    assert_eq!(state.images().unwrap().len(), 1);
    // A beat with nothing changed carries its sequences alone.
    let before = state.clone();
    let changes = applied(
        state
            .apply(&change(2, 1), &catalog, &mut dictionaries)
            .unwrap(),
    );
    assert!(!changes.sections && moved(&before, &state).is_empty());
    assert_eq!(state.mounts(), Some(&[3][..]));
    assert_eq!(state.beat_seq(), 2);
    let mut report = change(3, 2);
    report.images = Some(facts::MemoryImages {
        images: vec![facts::MemoryImage {
            checkpoint: "not an artifact".to_owned(),
            mapped: false,
        }],
    });
    assert!(state.apply(&report, &catalog, &mut dictionaries).is_err());
}

#[test]
fn the_scheduler_checks_catch_inconsistent_reports() {
    let catalog = catalog();
    let mut dictionaries = Dictionaries::default();
    let mut state = NodeState::new();
    let allocatable = held(&[(SANDBOX, 100), (VCPU, 64_000), (MEMORY, 256)]);
    let mut report = full_report(1, 1, &[(0, tenant(0), &[(MEMORY, 200)])], &[(MEMORY, 100)]);
    applied(state.apply(&report, &catalog, &mut dictionaries).unwrap());
    assert!(state.check(&allocatable).is_some());
    report.totals.as_mut().unwrap().offered = None;
    report.totals.as_mut().unwrap().committed = Some(occupancy(&[(MEMORY, 150)]));
    let mut state = NodeState::new();
    applied(
        state
            .apply(&report, &catalog, &mut Dictionaries::default())
            .unwrap(),
    );
    assert_eq!(
        state.check(&allocatable),
        Some("the tenants do not hold what the totals commit")
    );
}

/// What a node sells bounds what it holds, what it offers, and both together.
#[test]
fn a_node_holds_and_offers_no_more_than_it_sells() {
    let catalog = catalog();
    let allocatable = held(&[(SANDBOX, 100), (VCPU, 64_000), (MEMORY, 256)]);
    let read = |committed: u64, offered: u64| {
        let mut state = NodeState::new();
        let held = [(MEMORY, committed)];
        let report = full_report(1, 1, &[(0, tenant(0), &held)], &[(MEMORY, offered)]);
        applied(
            state
                .apply(&report, &catalog, &mut Dictionaries::default())
                .unwrap(),
        );
        state.check(&allocatable)
    };
    assert_eq!(read(200, 56), None);
    assert!(read(257, 0).is_some());
    assert!(read(1, 257).is_some());
    assert!(read(200, 57).is_some());
}

/// A tenant's holding of a resource the node does not sell cannot be charged: it ends the
/// stream, and is not dropped in silence.
#[test]
fn a_holding_of_an_unnamed_resource_ends_the_stream() {
    let mut report = full_report(1, 1, &[(0, tenant(0), &[(MEMORY, 1)])], &[]);
    let upserts = &mut report.tenants.as_mut().unwrap().upserts;
    upserts[0].held = Some(occupancy(&[(17, 1)]));
    let applied = NodeState::new().apply(&report, &catalog(), &mut Dictionaries::default());
    assert!(applied.is_err());
}

/// Stock and holdings a report leaves out were not read: what was read last stays. Whole
/// sections with nothing in them say that nothing is there.
#[test]
fn a_section_left_out_is_not_an_empty_one() {
    let catalog = catalog();
    let mut dictionaries = Dictionaries::default();
    let mut state = NodeState::new();
    let stated = |state_seq| {
        let mut report = full_report(state_seq, 1, &[], &[]);
        report.tenant_dict = vec![facts::TenantDictEntry {
            ordinal: 0,
            tenant_id: tenant(0).to_string(),
        }];
        report.warm_keys_reset = true;
        report.warm_keys = vec![facts::WarmKeyDictEntry {
            ordinal: 0,
            key: "k1".to_owned(),
        }];
        report
    };
    let mut report = stated(1);
    let readiness = crate::digest::readiness_byte(true, false, false, false, false, false);
    report.holdings = Some(facts::HoldingsSection {
        revision: 1,
        upserts: vec![facts::TemplateHolding {
            template: "aaaaaaaa/base@1".to_owned(),
            identity_digest: "sha256:ab".to_owned(),
            head: true,
            ..facts::TemplateHolding::default()
        }],
        removed: Vec::new(),
        digest: crate::digest::holding_entry_hash("aaaaaaaa/base@1", "sha256:ab", readiness),
        cut: false,
    });
    report.warm = Some(facts::WarmSection {
        upserts: vec![facts::WarmStockEntry {
            tenant_ordinal: 0,
            key_ordinal: 0,
            ready: 3,
            creating: 0,
            oldest_ready_age_secs: None,
        }],
        removed: Vec::new(),
        digest: test_support::warm_digest(&[(&tenant(0).to_string(), "k1", 3, 0, None)]),
    });
    applied(state.apply(&report, &catalog, &mut dictionaries).unwrap());
    let before = state.clone();
    applied(
        state
            .apply(&change(2, 1), &catalog, &mut dictionaries)
            .unwrap(),
    );
    assert_eq!(state.holdings().unwrap().templates.len(), 1);
    assert_eq!(state.warm().len(), 1);
    // Nothing moved, so nothing was copied.
    assert!(state.warm().is(before.warm()));

    // Another report of the same room says that the stock went.
    let mut report = change(3, 2);
    report.warm = Some(facts::WarmSection {
        upserts: Vec::new(),
        removed: vec![facts::WarmStockRef {
            tenant_ordinal: 0,
            key_ordinal: 0,
        }],
        digest: 0,
    });
    applied(state.apply(&report, &catalog, &mut dictionaries).unwrap());
    assert_eq!(state.warm().len(), 0);
    assert_eq!(before.warm().len(), 1, "a reader keeps what it read");
    // A whole report states both sections, empty.
    let mut report = stated(4);
    report.holdings = Some(facts::HoldingsSection {
        revision: 2,
        ..facts::HoldingsSection::default()
    });
    report.warm = Some(facts::WarmSection::default());
    applied(state.apply(&report, &catalog, &mut dictionaries).unwrap());
    assert!(state.holdings().unwrap().templates.is_empty());
}
