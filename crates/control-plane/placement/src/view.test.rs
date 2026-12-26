use std::collections::BTreeMap;

use agentrun_fact_wire::FactPayload;
use agentrun_fact_wire::node::v1 as facts;
use proptest::prelude::*;

use super::*;
use crate::testkit::{
    self, Fed, FedView, MEMORY, SANDBOX, VCPU, full_report, held, key, occupancy, tenant,
    tenants_digest,
};

fn view() -> FedView {
    FedView::new()
}

fn members(keys: &[NodeKey]) -> BTreeSet<NodeKey> {
    keys.iter().cloned().collect()
}

fn open(view: &mut FedView, node: &NodeKey, report: facts::StateReport, now: UnixMs) {
    view.attach(node.clone(), now);
    view.apply(
        node,
        &FactPayload::inventory(testkit::inventory(node.node_id.as_str(), 1)),
        now,
    )
    .unwrap();
    view.apply(node, &FactPayload::state(report), now).unwrap();
}

#[test]
fn the_list_states_the_starts_under_way_and_the_smaller_of_the_two_disks() {
    let mut view = view();
    let nodes = [key("node-a", 1), key("node-b", 1)];
    view.set_membership(members(&nodes));
    let silent = full_report(1, 1, &[], &[]);
    let mut stated = silent.clone();
    let counts = facts::SandboxCounts {
        inflight: 7,
        ..facts::SandboxCounts::default()
    };
    stated.counts = Some(counts);
    stated.disk = Some(facts::DiskState {
        free_sandbox_bytes: 9_000 << 20,
        free_artifact_bytes: (300 << 20) + 5,
    });
    open(&mut view, &nodes[0], stated, UnixMs(0));
    open(
        &mut view,
        &nodes[1],
        facts::StateReport {
            disk: None,
            ..silent
        },
        UnixMs(0),
    );
    let list = view.nodes();
    let of = |node: &NodeKey| {
        let node = list.get(node).unwrap();
        (node.starting, node.free_disk_mib)
    };
    assert_eq!(of(&nodes[0]), (7, Some(300)));
    // A disk that is not stated is not taken for a free one.
    assert_eq!(of(&nodes[1]), (0, None));
}

#[test]
fn a_node_counts_once_its_stream_opened() {
    let mut view = view();
    let a = key("node-a", 1);
    view.set_membership(members(std::slice::from_ref(&a)));
    view.attach(a.clone(), UnixMs(0));
    view.apply(
        &a,
        &FactPayload::inventory(testkit::inventory("node-a", 1)),
        UnixMs(0),
    )
    .unwrap();
    assert!(!view.is_live(&a));
    assert!(view.totals().capacity.is_empty());
    assert!(view.nodes().is_empty());
    view.apply(
        &a,
        &FactPayload::state(full_report(
            1,
            1,
            &[(0, tenant(0), &[(SANDBOX, 2), (MEMORY, 64)])],
            &[(MEMORY, 32)],
        )),
        UnixMs(10),
    )
    .unwrap();
    assert!(view.is_live(&a));
    let totals = view.totals();
    assert_eq!(totals.capacity.get("memory"), 256);
    assert_eq!(totals.headroom.get("memory"), 160);
    assert_eq!(totals.usage[&tenant(0)].get("sandbox"), 2);
    assert_eq!(running_of(&totals.usage[&tenant(0)]), 2);
    let nodes = view.nodes();
    assert_eq!(nodes.len(), 1);
    assert!(nodes[0].placeable);
    assert_eq!(nodes[0].free.get("memory"), 160);
    assert_eq!(*view.totals(), view.rebuild_totals());
}

#[test]
fn a_silent_node_holds_nothing() {
    let mut view = view();
    let a = key("node-a", 1);
    view.set_membership(members(std::slice::from_ref(&a)));
    open(
        &mut view,
        &a,
        full_report(1, 1, &[(0, tenant(0), &[(VCPU, 1_000)])], &[]),
        UnixMs(0),
    );
    view.refresh(UnixMs(14_999));
    assert!(view.is_live(&a));
    view.refresh(UnixMs(15_000));
    assert!(!view.is_live(&a));
    assert_eq!(*view.totals(), LiveTotals::default());
    assert!(!view.nodes()[0].placeable);
    // A frame brings it back.
    view.heard(&a, UnixMs(16_000));
    assert!(view.is_live(&a));
    assert_eq!(view.totals().usage[&tenant(0)].get("vcpu"), 1_000);
}

/// Between a late beat and silence a node is quiet: it still counts, and the list says so once.
#[test]
fn a_node_whose_beat_is_overdue_is_quiet_until_it_speaks() {
    let mut view = view();
    let (a, b) = (key("node-a", 1), key("node-b", 1));
    view.set_membership(members(&[a.clone(), b.clone()]));
    let holds = |tenant_of| full_report(1, 1, &[(0, tenant(tenant_of), &[(VCPU, 1_000)])], &[]);
    open(&mut view, &a, holds(0), UnixMs(0));
    open(&mut view, &b, holds(1), UnixMs(0));
    let quiet = |view: &mut NodeView| -> Vec<bool> {
        let list = view.nodes();
        [&a, &b].map(|key| list.get(key).unwrap().quiet).to_vec()
    };
    view.refresh(UnixMs(7_499));
    assert_eq!(quiet(&mut view), [false, false]);
    // One speaks in time, by a frame that brings no facts.
    view.heard(&b, UnixMs(7_499));
    view.refresh(UnixMs(7_500));
    assert_eq!(quiet(&mut view), [true, false]);
    assert!(view.is_live(&a) && view.nodes().get(&a).unwrap().placeable);
    assert_eq!(*view.totals(), view.rebuild_totals());
    assert_eq!(view.totals().usage.len(), 2);

    view.heard(&a, UnixMs(9_000));
    view.refresh(UnixMs(9_100));
    assert_eq!(quiet(&mut view), [false, false]);

    // It is quiet again, then silent, and holds nothing; a new channel of it starts clear.
    view.refresh(UnixMs(16_500));
    assert_eq!(quiet(&mut view), [true, true]);
    view.refresh(UnixMs(24_000));
    assert!(!view.is_live(&a) && !view.is_live(&b));
    assert_eq!(quiet(&mut view), [false, false]);
    assert_eq!(*view.totals(), LiveTotals::default());
    view.detach(&a);
    open(&mut view, &a, holds(0), UnixMs(25_000));
    view.refresh(UnixMs(25_100));
    assert_eq!(quiet(&mut view), [false, false]);
    assert!(view.is_live(&a));
}

#[test]
fn facts_of_another_incarnation_are_dropped_and_leaving_detaches() {
    let mut view = view();
    let a = key("node-a", 1);
    let a2 = key("node-a", 2);
    view.set_membership(members(std::slice::from_ref(&a)));
    open(&mut view, &a, full_report(1, 1, &[], &[]), UnixMs(0));
    assert_eq!(
        view.apply(
            &a2,
            &FactPayload::inventory(testkit::inventory("node-a", 2)),
            UnixMs(1)
        )
        .unwrap(),
        Fed::Dropped
    );
    let gone = view.set_membership(members(std::slice::from_ref(&a2)));
    assert_eq!(gone, vec![a.clone()]);
    assert_eq!(*view.totals(), LiveTotals::default());
    assert_eq!(
        view.apply(
            &a2,
            &FactPayload::inventory(testkit::inventory("node-a", 2)),
            UnixMs(1)
        )
        .unwrap(),
        Fed::Dropped
    );
}

#[test]
fn a_draining_node_adds_capacity_and_no_headroom() {
    let mut view = view();
    let a = key("node-a", 1);
    view.set_membership(members(std::slice::from_ref(&a)));
    let mut report = full_report(1, 1, &[], &[]);
    report.host = Some(testkit::host(true));
    open(&mut view, &a, report, UnixMs(0));
    assert_eq!(view.totals().capacity.get("memory"), 256);
    assert!(view.totals().headroom.is_empty());
    assert!(!view.nodes()[0].placeable);
}

#[test]
fn an_inventory_clears_refusal_memory_and_snapshots_are_shared() {
    let mut view = view();
    let a = key("node-a", 1);
    view.set_membership(members(std::slice::from_ref(&a)));
    open(&mut view, &a, full_report(1, 1, &[], &[]), UnixMs(0));
    let first = view.nodes();
    let second = view.nodes();
    assert!(Arc::ptr_eq(&first[0], &second[0]));
    view.remember(&a, |memory| {
        memory.remember(
            &agentrun_scheduling::Refusal {
                code: agentrun_scheduling::RejectionCode::StaticInfeasible,
                subject: None,
                holdings_revision: 0,
            },
            &agentrun_scheduling::RefusalQuery {
                shape: agentrun_scheduling::ShapeDigest([0; 16]),
                workload: agentrun_scheduling::WorkloadDigest([0; 16]),
                subjects: &[],
                holds_image: false,
            },
            first[0].revisions(),
            UnixMs(0),
        );
    });
    // The next list carries it; the one a dispatch holds stays as it was.
    assert_eq!(view.nodes()[0].refusals.len(), 1);
    assert!(first[0].refusals.is_empty());
    view.apply(
        &a,
        &FactPayload::inventory(testkit::inventory("node-a", 1)),
        UnixMs(1),
    )
    .unwrap();
    let third = view.nodes();
    assert!(!Arc::ptr_eq(&first[0], &third[0]));
    assert_eq!(*first[0], *third[0]);
}

#[test]
fn a_gap_keeps_the_last_state() {
    let mut view = view();
    let a = key("node-a", 1);
    view.set_membership(members(std::slice::from_ref(&a)));
    open(
        &mut view,
        &a,
        full_report(1, 1, &[(0, tenant(0), &[(VCPU, 1_000)])], &[]),
        UnixMs(0),
    );
    let gap = facts::StateReport {
        state_seq: 5,
        base_seq: 4,
        beat_seq: 5,
        ..facts::StateReport::default()
    };
    let fed = view.apply(&a, &FactPayload::state(gap), UnixMs(7)).unwrap();
    assert_eq!(fed, Fed::Gap);
    assert!(view.is_live(&a));
    assert_eq!(view.totals().usage[&tenant(0)].get("vcpu"), 1_000);
    view.apply(
        &a,
        &FactPayload::state(full_report(6, 2, &[], &[])),
        UnixMs(9),
    )
    .unwrap();
    assert!(view.totals().usage.is_empty());
}

// ---- The view kept in place against the view built whole.

#[derive(Clone, Debug)]
enum Step {
    Members(u8),
    Attach(usize),
    Detach(usize),
    /// The node states its inventory, with so much memory.
    Inventory {
        node: usize,
        memory: u64,
    },
    Full {
        node: usize,
        tenants: Vec<(usize, u64, u64)>,
        offered: u64,
        draining: bool,
    },
    Upsert {
        node: usize,
        tenant: usize,
        sandboxes: u64,
        memory: u64,
    },
    Remove {
        node: usize,
        tenant: usize,
    },
    Drain {
        node: usize,
        draining: bool,
    },
    /// The node holds the templates of the mask: the first two realized, the others by name.
    Holds {
        node: usize,
        mask: u8,
    },
    /// The node has so many idle sandboxes of the first tenant.
    Stock {
        node: usize,
        ready: u64,
    },
    /// The node refused creates of so many vCPUs for good.
    Refuses {
        node: usize,
        shape: u8,
    },
    BadBase(usize),
    Heard(usize),
    Advance(u64),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0..8u8).prop_map(Step::Members),
        (0..3usize).prop_map(Step::Attach),
        (0..3usize).prop_map(Step::Detach),
        (0..3usize, 1..4u64).prop_map(|(node, quarters)| Step::Inventory {
            node,
            memory: quarters * 64
        }),
        (
            0..3usize,
            proptest::collection::vec((0..3usize, 0..5u64, 0..40u64), 0..3),
            0..20u64,
            any::<bool>()
        )
            .prop_map(|(node, tenants, offered, draining)| Step::Full {
                node,
                tenants,
                offered,
                draining
            }),
        (0..3usize, 0..3usize, 0..5u64, 0..40u64).prop_map(|(node, tenant, sandboxes, memory)| {
            Step::Upsert {
                node,
                tenant,
                sandboxes,
                memory,
            }
        }),
        (0..3usize, 0..3usize).prop_map(|(node, tenant)| Step::Remove { node, tenant }),
        (0..3usize, any::<bool>()).prop_map(|(node, draining)| Step::Drain { node, draining }),
        (0..3usize, 0..16u8).prop_map(|(node, mask)| Step::Holds { node, mask }),
        (0..3usize, 0..3u64).prop_map(|(node, ready)| Step::Stock { node, ready }),
        (0..3usize, 0..3u8).prop_map(|(node, shape)| Step::Refuses { node, shape }),
        (0..3usize).prop_map(Step::BadBase),
        (0..3usize).prop_map(Step::Heard),
        (0..9_000u64).prop_map(Step::Advance),
    ]
}

fn node_key(index: usize) -> NodeKey {
    key(["node-a", "node-b", "node-c"][index], 1)
}

/// What the test knows each node holds per tenant, to state digests.
type Model = BTreeMap<usize, BTreeMap<usize, (u64, u64)>>;

fn tenant_vector(sandboxes: u64, memory: u64) -> ResourceVector {
    held(&[(SANDBOX, sandboxes), (MEMORY, memory)])
}

fn digest(model: &BTreeMap<usize, (u64, u64)>) -> u64 {
    tenants_digest(
        &model
            .iter()
            .map(|(t, (s, m))| (tenant(*t), tenant_vector(*s, *m)))
            .collect::<Vec<_>>(),
    )
}

fn committed(model: &BTreeMap<usize, (u64, u64)>) -> facts::OccupancyVector {
    let (s, m) = model
        .values()
        .fold((0, 0), |(s, m), (ts, tm)| (s + ts, m + tm));
    occupancy(&[(SANDBOX, s), (MEMORY, m)])
}

fn dict() -> Vec<facts::TenantDictEntry> {
    (0..3)
        .map(|t| facts::TenantDictEntry {
            ordinal: t as u32,
            tenant_id: tenant(t).to_string(),
        })
        .collect()
}

const TEMPLATES: [&str; 4] = ["t/a@1", "t/b@1", "t/c@1", "t/d@1"];

fn holding(template: usize) -> facts::TemplateHolding {
    facts::TemplateHolding {
        template: TEMPLATES[template].to_owned(),
        identity_digest: format!("sha256:{}", "a".repeat(64)),
        realized: template < 2,
        ..facts::TemplateHolding::default()
    }
}

fn holding_hash(held: &facts::TemplateHolding) -> u64 {
    use agentrun_fact_wire::digest::{holding_entry_hash, readiness_byte};
    let readiness = readiness_byte(false, false, held.realized, false, false, false);
    holding_entry_hash(&held.template, &held.identity_digest, readiness)
}

/// A list as its values were when it was taken.
fn copied(list: &crate::nodes::NodeList) -> Vec<NodeSnapshot> {
    list.iter().map(|node| (**node).clone()).collect()
}

fn run(view: &mut FedView, model: &mut Model, now: &mut u64, step: &Step) {
    let at = UnixMs(*now);
    match step {
        Step::Members(mask) => {
            let keys: BTreeSet<NodeKey> = (0..3)
                .filter(|i| mask & (1 << i) != 0)
                .map(node_key)
                .collect();
            for gone in view.set_membership(keys) {
                let index = ["node-a", "node-b", "node-c"]
                    .iter()
                    .position(|name| *name == gone.node_id.as_str())
                    .unwrap();
                model.remove(&index);
            }
        }
        Step::Attach(node) => {
            view.attach(node_key(*node), at);
            model.remove(node);
        }
        Step::Detach(node) => {
            view.detach(&node_key(*node));
            model.remove(node);
        }
        Step::Inventory { node, memory } => {
            let key = node_key(*node);
            let mut inventory = testkit::inventory(key.node_id.as_str(), 1);
            inventory.inventory_revision = view.inventory(&key).map_or(0, |held| held.revision) + 1;
            for entry in &mut inventory.allocatable.as_mut().unwrap().entries {
                if entry.name == "memory" {
                    entry.quantity = *memory;
                }
            }
            let _ = view.apply(&key, &FactPayload::inventory(inventory), at);
        }
        Step::Full {
            node,
            tenants,
            offered,
            draining,
        } => {
            let key = node_key(*node);
            let seq = view.state(&key).map_or(0, NodeState::state_seq) + 1;
            let mut holdings = BTreeMap::new();
            for (t, s, m) in tenants {
                holdings.insert(*t, (*s, *m));
            }
            holdings.retain(|_, (s, m)| *s + *m > 0);
            let report = facts::StateReport {
                state_seq: seq,
                base_seq: 0,
                beat_seq: seq,
                totals: Some(facts::StateTotals {
                    capacity_revision: seq,
                    committed: Some(committed(&holdings)),
                    offered: Some(occupancy(&[(MEMORY, *offered)])),
                    ..facts::StateTotals::default()
                }),
                tenants: Some(facts::TenantSection {
                    upserts: holdings
                        .iter()
                        .map(|(t, (s, m))| facts::TenantOccupancy {
                            tenant_ordinal: *t as u32,
                            held: Some(occupancy(&[(SANDBOX, *s), (MEMORY, *m)])),
                        })
                        .collect(),
                    removed: Vec::new(),
                    digest: digest(&holdings),
                }),
                host: Some(testkit::host(*draining)),
                tenant_dict: dict(),
                ..facts::StateReport::default()
            };
            if let Ok(Fed::Taken) = view.apply(&key, &FactPayload::state(report), at) {
                model.insert(*node, holdings);
            }
        }
        Step::Upsert {
            node,
            tenant: t,
            sandboxes,
            memory,
        } => {
            let key = node_key(*node);
            let Some(state) = view.state(&key).filter(|state| state.is_initialized()) else {
                return;
            };
            let mut next = model.get(node).cloned().unwrap_or_default();
            next.insert(*t, (*sandboxes, *memory));
            let report = facts::StateReport {
                state_seq: state.state_seq() + 1,
                base_seq: state.state_seq(),
                beat_seq: state.state_seq() + 1,
                tenants: Some(facts::TenantSection {
                    upserts: vec![facts::TenantOccupancy {
                        tenant_ordinal: *t as u32,
                        held: Some(occupancy(&[(SANDBOX, *sandboxes), (MEMORY, *memory)])),
                    }],
                    removed: Vec::new(),
                    digest: digest(&next),
                }),
                totals: Some(facts::StateTotals {
                    capacity_revision: state.state_seq() + 1,
                    committed: Some(committed(&next)),
                    ..facts::StateTotals::default()
                }),
                tenant_dict: dict(),
                ..facts::StateReport::default()
            };
            if let Ok(Fed::Taken) = view.apply(&key, &FactPayload::state(report), at) {
                model.insert(*node, next);
            }
        }
        Step::Remove { node, tenant: t } => {
            let key = node_key(*node);
            let Some(state) = view.state(&key).filter(|state| state.is_initialized()) else {
                return;
            };
            let mut next = model.get(node).cloned().unwrap_or_default();
            if next.remove(t).is_none() {
                return;
            }
            let report = facts::StateReport {
                state_seq: state.state_seq() + 1,
                base_seq: state.state_seq(),
                beat_seq: state.state_seq() + 1,
                tenants: Some(facts::TenantSection {
                    upserts: Vec::new(),
                    removed: vec![*t as u32],
                    digest: digest(&next),
                }),
                ..facts::StateReport::default()
            };
            if let Ok(Fed::Taken) = view.apply(&key, &FactPayload::state(report), at) {
                model.insert(*node, next);
            }
        }
        Step::Drain { node, draining } => {
            let key = node_key(*node);
            let Some(state) = view.state(&key).filter(|state| state.is_initialized()) else {
                return;
            };
            let report = facts::StateReport {
                state_seq: state.state_seq() + 1,
                base_seq: state.state_seq(),
                beat_seq: state.state_seq() + 1,
                host: Some(testkit::host(*draining)),
                ..facts::StateReport::default()
            };
            let _ = view.apply(&key, &FactPayload::state(report), at);
        }
        Step::Holds { node, mask } => {
            let key = node_key(*node);
            let Some(state) = view.state(&key).filter(|state| state.is_initialized()) else {
                return;
            };
            let held = |template: &usize| mask & (1 << template) != 0;
            let removed = state.holdings().map_or(Vec::new(), |holdings| {
                (0..4)
                    .filter(|template| !held(template))
                    .map(|template| TEMPLATES[template].to_owned())
                    .filter(|template| holdings.templates.contains_key(template.as_str()))
                    .collect()
            });
            let revision = state.holdings().map_or(0, |holdings| holdings.revision) + 1;
            let upserts: Vec<_> = (0..4).filter(held).map(holding).collect();
            let mut digest = 0u64;
            for held in &upserts {
                digest = digest.wrapping_add(holding_hash(held));
            }
            let report = facts::StateReport {
                state_seq: state.state_seq() + 1,
                base_seq: state.state_seq(),
                beat_seq: state.state_seq() + 1,
                holdings: Some(facts::HoldingsSection {
                    revision,
                    upserts,
                    removed,
                    digest,
                    cut: false,
                }),
                ..facts::StateReport::default()
            };
            // A channel that waits for a full report takes no other.
            let _ = view.apply(&key, &FactPayload::state(report), at);
        }
        Step::Stock { node, ready } => {
            let key = node_key(*node);
            let Some(state) = view.state(&key).filter(|state| state.is_initialized()) else {
                return;
            };
            let mut report = facts::StateReport {
                state_seq: state.state_seq() + 1,
                base_seq: state.state_seq(),
                beat_seq: state.state_seq() + 1,
                warm_keys: vec![facts::WarmKeyDictEntry {
                    ordinal: 0,
                    key: "k".to_owned(),
                }],
                tenant_dict: dict(),
                ..facts::StateReport::default()
            };
            let entry = facts::WarmStockEntry {
                tenant_ordinal: 0,
                key_ordinal: 0,
                ready: *ready,
                creating: 0,
                oldest_ready_age_secs: None,
            };
            let digest = testkit::warm_digest(&[(tenant(0).as_str(), "k", *ready, 0, None)]);
            report.warm = Some(facts::WarmSection {
                upserts: vec![entry],
                removed: Vec::new(),
                digest,
            });
            if let Ok(Fed::Taken) = view.apply(&key, &FactPayload::state(report), at) {
                let stock = view.stock_view(&key).unwrap().stock;
                let idle: u64 = stock.iter().map(|(_, stock)| stock.ready).sum();
                assert_eq!(idle, *ready);
            }
        }
        Step::Refuses { node, shape } => {
            let refusal = agentrun_scheduling::Refusal {
                code: agentrun_scheduling::RejectionCode::StaticInfeasible,
                subject: None,
                holdings_revision: 0,
            };
            let refused = agentrun_scheduling::RefusalQuery {
                shape: agentrun_scheduling::ShapeDigest([*shape; 16]),
                workload: agentrun_scheduling::WorkloadDigest([0; 16]),
                subjects: &[],
                holds_image: false,
            };
            let key = node_key(*node);
            let stood = agentrun_scheduling::NodeRevisions {
                incarnation: key.incarnation,
                capacity_revision: 0,
                holdings_revision: 0,
            };
            view.remember(&key, |memory| {
                memory.remember(&refusal, &refused, stood, at);
            });
        }
        Step::BadBase(node) => {
            let report = facts::StateReport {
                state_seq: 1_000,
                base_seq: 999,
                beat_seq: 1_000,
                ..facts::StateReport::default()
            };
            let _ = view.apply(&node_key(*node), &FactPayload::state(report), at);
        }
        Step::Heard(node) => view.heard(&node_key(*node), at),
        Step::Advance(ms) => {
            *now += ms;
            view.refresh(UnixMs(*now));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn the_view_kept_in_place_equals_the_view_built_whole(
        // Whether a round takes the list after the step: what moved before then adds up.
        steps in proptest::collection::vec((step(), any::<bool>()), 1..80),
    ) {
        let mut view = view();
        view.set_membership((0..3).map(node_key).collect());
        let mut model = Model::new();
        let mut now = 0;
        let mut held = Vec::new();
        for (step, takes) in &steps {
            run(&mut view, &mut model, &mut now, step);
            prop_assert_eq!(view.totals(), &view.rebuild_totals(), "after {:?}", step);
            // The most of each resource that one live node has, whether it drains or not.
            let live = (0..3).map(node_key).filter(|node| view.is_live(node));
            let sizes: Vec<_> = live
                .filter_map(|node| Some(view.inventory(&node)?.allocatable.get("memory")))
                .collect();
            let bound = view.bound().map(|bound| bound.get("memory"));
            prop_assert_eq!(bound, sizes.into_iter().max(), "after {:?}", step);
            if matches!(step, Step::Advance(_)) {
                for node in (0..3).map(node_key) {
                    let live = view.is_live_at(&node, UnixMs(now));
                    prop_assert_eq!(view.is_live(&node), live, "{} at {}", node, now);
                }
            }
            if !takes {
                continue;
            }
            let list = view.nodes();
            prop_assert_eq!(copied(&list), view.nodes_rebuilt(), "after {:?}", step);
            for template in TEMPLATES {
                let holders = list.holders(template);
                let mut places: Vec<usize> =
                    (0..holders.len()).filter_map(|index| holders.place(index)).collect();
                places.sort_unstable();
                let scan: Vec<usize> = (0..list.len())
                    .filter(|place| {
                        let holdings = list[*place].holdings.as_ref();
                        holdings
                            .and_then(|held| held.get(template))
                            .is_some_and(|held| held.flags.realized)
                    })
                    .collect();
                prop_assert_eq!(places, scan, "{} after {:?}", template, step);
            }
            held.push((copied(&list), list));
        }
        // Whoever held a list has the nodes it was given.
        for (was, list) in held {
            prop_assert_eq!(was, copied(&list));
        }
    }
}

#[test]
fn an_operator_s_drain_is_listed_only_as_its_operator_s() {
    let mut view = testkit::open_view(1, 0, UnixMs(0));
    let node = testkit::key("node-0", 1);
    assert!(view.nodes()[0].live && !view.nodes()[0].operator_drain);

    let mut report = testkit::full_report(2, 1, &[], &[]);
    report.host = Some(testkit::host(true));
    view.apply(&node, &FactPayload::state(report), UnixMs(1))
        .unwrap();
    assert!(view.nodes()[0].operator_drain && !view.nodes()[0].placeable);

    // A fence of the node's own closes its admission, and is no operator's drain.
    let mut fenced = testkit::full_report(3, 1, &[], &[]);
    let mut host = testkit::host(false);
    host.draining = true;
    fenced.host = Some(host);
    view.apply(&node, &FactPayload::state(fenced), UnixMs(2))
        .unwrap();
    assert!(!view.nodes()[0].operator_drain && !view.nodes()[0].placeable);
}

#[test]
fn a_cell_names_each_tenant_whose_holdings_moved_once() {
    let mut view = view();
    let (a, b) = (key("node-a", 1), key("node-b", 1));
    view.set_membership(members(&[a.clone(), b.clone()]));
    assert!(view.cell().is_none(), "no node takes creates");
    let one: &[(u32, u64)] = &[(testkit::SANDBOX, 1)];
    let two: &[(u32, u64)] = &[(testkit::SANDBOX, 2)];
    open(
        &mut view,
        &a,
        full_report(1, 1, &[(1, tenant(0), one), (2, tenant(1), one)], &[]),
        UnixMs(0),
    );
    open(
        &mut view,
        &b,
        full_report(1, 1, &[(1, tenant(1), two)], &[]),
        UnixMs(0),
    );
    let moved = |view: &mut FedView| -> BTreeMap<TenantId, u32> {
        view.cell()
            .unwrap()
            .moved
            .iter()
            .map(|(tenant, held)| (*tenant, running_of(held)))
            .collect()
    };
    assert_eq!(
        moved(&mut view),
        BTreeMap::from([(tenant(0), 1), (tenant(1), 3)])
    );
    assert!(moved(&mut view).is_empty());
    // A node that leaves takes what its tenants held with it, to nothing for one of them.
    view.detach(&a);
    assert_eq!(
        moved(&mut view),
        BTreeMap::from([(tenant(0), 0), (tenant(1), 2)])
    );
}

/// The totals are the sums of every live node's, by tenant; a node that said nothing yet is no
/// part of them, and one that left takes its own away.
#[test]
fn the_totals_of_a_cell_are_the_sums_of_its_reports() {
    let mut view = view();
    let nodes = [key("node-a", 1), key("node-b", 1), key("node-c", 1)];
    view.set_membership(members(&nodes));
    let holds = |sandboxes| full_report(1, 1, &[(0, tenant(0), &[(SANDBOX, sandboxes)])], &[]);
    open(&mut view, &nodes[0], holds(3), UnixMs(0));
    open(&mut view, &nodes[1], holds(4), UnixMs(0));
    view.attach(nodes[2].clone(), UnixMs(0));
    assert_eq!(view.live_nodes(), 2);
    assert_eq!(view.totals().capacity.get("sandbox"), 200);
    assert_eq!(view.totals().usage[&tenant(0)].get("sandbox"), 7);
    assert_eq!(view.totals().usage.get(&tenant(1)), None);
    view.detach(&nodes[0]);
    assert_eq!(view.live_nodes(), 1);
    assert_eq!(view.totals().capacity.get("sandbox"), 100);
    assert_eq!(view.totals().usage[&tenant(0)].get("sandbox"), 4);
}

/// Everything a take or a restore reads of a node reaches its entry in the list.
#[test]
fn a_node_s_entry_says_what_it_last_reported() {
    use agentrun_scheduling::{PressureLevel, WarmKeyText};
    let mut view = view();
    let a = key("node-a", 1);
    view.set_membership(members(std::slice::from_ref(&a)));
    view.attach(a.clone(), UnixMs(0));
    let mut inventory = testkit::inventory("node-a", 1);
    inventory.cpu.as_mut().unwrap().qualified_templates = vec!["t2".to_owned(), "t9".to_owned()];
    view.apply(&a, &FactPayload::inventory(inventory), UnixMs(0))
        .unwrap();
    let report = |state_seq, ready, elevated| {
        let FactPayload::State(report) = testkit::stock_report(state_seq, 0, "k1", ready) else {
            unreachable!("a state");
        };
        let mut report = facts::StateReport::clone(&report);
        let host = report.host.as_mut().unwrap();
        host.traffic_degraded = elevated;
        if elevated {
            host.pressure = facts::Pressure::Elevated as i32;
        }
        FactPayload::state(report)
    };
    view.apply(&a, &report(1, 2, true), UnixMs(1_000)).unwrap();
    let entry = Arc::clone(&view.nodes()[0]);
    assert_eq!(entry.traits.cpu_templates, ["t2", "t9"]);
    assert_eq!(entry.pressure, PressureLevel::Elevated);
    assert!(entry.traffic_degraded && entry.placeable);
    let stock = (tenant(0), WarmKeyText::parse("k1").unwrap());
    assert_eq!(entry.warm_stock.get(&stock).unwrap().ready, 2);
    // The next report replaces it, and leaves what was handed out.
    view.apply(&a, &report(2, 1, false), UnixMs(2_000)).unwrap();
    let next = &view.nodes()[0];
    assert_eq!(next.warm_stock.get(&stock).unwrap().ready, 1);
    assert!(!next.traffic_degraded);
    assert_eq!(entry.warm_stock.get(&stock).unwrap().ready, 2);
}

/// Any frame keeps a node, a beat that says nothing new among them: an idle cell does not age
/// out.
#[test]
fn a_node_that_repeats_itself_stays() {
    let mut view = view();
    let a = key("node-a", 1);
    view.set_membership(members(std::slice::from_ref(&a)));
    open(&mut view, &a, full_report(1, 1, &[], &[]), UnixMs(1_000));
    view.heard(&a, UnixMs(14_000));
    view.refresh(UnixMs(15_999));
    assert!(view.is_live(&a));
    let beat = facts::StateReport {
        state_seq: 2,
        base_seq: 1,
        beat_seq: 2,
        ..facts::StateReport::default()
    };
    view.apply(&a, &FactPayload::state(beat), UnixMs(28_000))
        .unwrap();
    view.refresh(UnixMs(42_999));
    assert!(view.is_live(&a));
    view.refresh(UnixMs(43_000));
    assert!(!view.is_live(&a));
}

/// The reader of a channel stamps what it hears without the view: a round of any length loses no
/// node that spoke meanwhile, and still finds the one that did not.
#[test]
fn a_view_held_for_twenty_seconds_loses_no_node_that_spoke() {
    let mut view = view();
    let nodes: Vec<NodeKey> = (0..4).map(|n| key(&format!("node-{n}"), 1)).collect();
    view.set_membership(members(&nodes));
    let mut pulses = Vec::new();
    for node in &nodes {
        pulses.push(view.attach(node.clone(), UnixMs(0)));
        let inventory = testkit::inventory(node.node_id.as_str(), 1);
        view.apply(node, &FactPayload::inventory(inventory), UnixMs(0))
            .unwrap();
        let report = FactPayload::state(full_report(1, 1, &[], &[]));
        view.apply(node, &report, UnixMs(0)).unwrap();
    }
    let round = &mut view;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for now in (5_000..=20_000).step_by(5_000) {
                for pulse in &pulses[1..] {
                    pulse.beat(UnixMs(now));
                }
            }
        });
    });
    round.refresh(UnixMs(20_000));
    let live: Vec<bool> = nodes.iter().map(|node| round.is_live(node)).collect();
    assert_eq!(live, [false, true, true, true]);
    assert_eq!(*view.totals(), view.rebuild_totals());
}
