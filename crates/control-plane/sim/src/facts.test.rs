use agentrun_fact_wire::{FactConsumer, FactEvent, FactPayload};
use agentrun_identity::{InstanceId, NodeId, Uuid};
use agentrun_scheduling::{MEMORY, SANDBOX, VCPU};

use super::*;

fn traits() -> NodeTraits {
    let incarnation = InstanceId::from_boot(1_767_225_600, Uuid::from_bytes([7; 16]));
    NodeTraits {
        key: NodeKey::new(NodeId::parse("node-0").unwrap(), incarnation),
        tag: NodeTag::from_value(1).unwrap(),
        allocatable: ResourceVector::of(&[(MEMORY, 8 << 30), (SANDBOX, 8), (VCPU, 8_000)]).unwrap(),
        beat_secs: 1,
    }
}

fn tenant(n: u64) -> TenantId {
    TenantId::from_value(n).unwrap()
}

fn one(memory_mib: u64) -> ResourceVector {
    ResourceVector::of(&[(MEMORY, memory_mib << 20), (SANDBOX, 1), (VCPU, 1_000)]).unwrap()
}

fn report(tenants: &[(TenantId, u64)], warm: &[(TenantId, &str, u64, u64)]) -> NodeReport {
    let mut committed = ResourceVector::new();
    let mut held = BTreeMap::new();
    for (t, mib) in tenants {
        let v = one(*mib);
        committed = committed.checked_add(&v).unwrap();
        let entry: &mut ResourceVector = held.entry(*t).or_default();
        *entry = entry.checked_add(&v).unwrap();
    }
    NodeReport {
        capacity_revision: 1 + tenants.len() as u64,
        committed,
        offered: ResourceVector::new(),
        tenants: held,
        warm: warm
            .iter()
            .map(|(t, k, ready, creating)| {
                (
                    (*t, WarmKeyText::parse(k).unwrap()),
                    WarmCount {
                        ready: *ready,
                        creating: *creating,
                        oldest_ready_age_secs: (*ready > 0).then_some(3),
                    },
                )
            })
            .collect(),
        draining: false,
        queued_tickets: 0,
        live_offers: 0,
    }
}

fn open(consumer: &mut FactConsumer, catalog: &WireCatalog) {
    let event = consumer
        .apply(&FactPayload::inventory(inventory(&traits(), catalog)))
        .unwrap();
    assert!(matches!(event, FactEvent::Inventory { opening: true, .. }));
}

fn applied(consumer: &mut FactConsumer, state: facts::StateReport) {
    match consumer.apply(&FactPayload::state(state)).unwrap() {
        FactEvent::State(_) => {}
        other => panic!("not applied: {other:?}"),
    }
}

#[test]
fn the_catalog_numbers_every_standard_resource() {
    let catalog = WireCatalog::standard().unwrap();
    assert_eq!(
        catalog.wire().descriptors.len(),
        standard_catalog().unwrap().len()
    );
    let occupancy = catalog.occupancy(&one(512));
    let ordinals: Vec<u32> = occupancy
        .entries
        .iter()
        .map(|e| e.catalog_ordinal)
        .collect();
    let mut sorted = ordinals.clone();
    sorted.sort_unstable();
    assert_eq!(
        ordinals, sorted,
        "an occupancy lists its ordinals ascending"
    );
    assert_eq!(ordinals.len(), 3);
    let zero = ResourceVector::of(&[(MEMORY, 0), (SANDBOX, 1)]).unwrap();
    assert_eq!(
        catalog.occupancy(&zero).entries.len(),
        1,
        "zero quantities are left out"
    );
}

#[test]
fn the_inventory_decodes_for_its_incarnation() {
    let catalog = WireCatalog::standard().unwrap();
    let mut consumer = FactConsumer::new(traits().key, false);
    open(&mut consumer, &catalog);
    let inventory = consumer.inventory().unwrap();
    assert_eq!(inventory.allocatable, traits().allocatable);
    assert_eq!(inventory.beat_ms, 1_000);
}

#[test]
fn change_reports_apply_on_the_full_one_without_a_gap() {
    let catalog = WireCatalog::standard().unwrap();
    let mut consumer = FactConsumer::new(traits().key, false);
    open(&mut consumer, &catalog);
    let mut reporter = ChannelReporter::new();
    applied(
        &mut consumer,
        reporter.full(&report(&[(tenant(1), 512)], &[]), &catalog),
    );
    assert!(consumer.is_open());
    // A tenant joins, another's holding grows, warm stock appears.
    let second = report(
        &[(tenant(1), 512), (tenant(1), 256), (tenant(2), 1_024)],
        &[(tenant(2), "k-1", 1, 0)],
    );
    applied(&mut consumer, reporter.change(&second, &catalog));
    let state = consumer.state();
    assert_eq!(
        state.tenant(&tenant(1)).unwrap(),
        &one(512).checked_add(&one(256)).unwrap()
    );
    assert_eq!(state.tenant(&tenant(2)).unwrap(), &one(1_024));
    assert_eq!(state.warm().count(), 1);
    assert!(state.check(&traits().allocatable).is_none());
    // A tenant leaves, warm stock goes: removals by ordinal.
    let third = report(&[(tenant(2), 1_024)], &[]);
    applied(&mut consumer, reporter.change(&third, &catalog));
    let state = consumer.state();
    assert!(state.tenant(&tenant(1)).is_none());
    assert_eq!(state.warm().count(), 0);
    assert_eq!(state.state_seq(), reporter.state_seq());
    // Nothing moved: totals only.
    applied(&mut consumer, reporter.change(&third, &catalog));
    assert_eq!(consumer.state().state_seq(), 4);
}

#[test]
fn a_report_on_another_base_is_a_gap_and_a_full_report_heals_it() {
    let catalog = WireCatalog::standard().unwrap();
    let mut consumer = FactConsumer::new(traits().key, false);
    open(&mut consumer, &catalog);
    let mut reporter = ChannelReporter::new();
    applied(
        &mut consumer,
        reporter.full(&report(&[(tenant(1), 512)], &[]), &catalog),
    );
    // A report the reader never applies (the node's state queue folded it away): the next one
    // names a base the reader does not hold.
    let _folded = reporter.change(&report(&[(tenant(1), 256)], &[]), &catalog);
    let next = reporter.change(&report(&[(tenant(1), 1_024)], &[]), &catalog);
    assert!(matches!(
        consumer.apply(&FactPayload::state(next)).unwrap(),
        FactEvent::Gap(_)
    ));
    assert_eq!(
        consumer.state().tenant(&tenant(1)).unwrap(),
        &one(512),
        "a gap applies nothing"
    );
    applied(
        &mut consumer,
        reporter.full(
            &report(&[(tenant(1), 1_024)], &[(tenant(1), "k", 0, 1)]),
            &catalog,
        ),
    );
    assert_eq!(consumer.state().tenant(&tenant(1)).unwrap(), &one(1_024));
    assert_eq!(consumer.state().warm().count(), 1);
}

#[test]
fn a_draining_node_states_it_in_a_change() {
    let catalog = WireCatalog::standard().unwrap();
    let mut consumer = FactConsumer::new(traits().key, false);
    open(&mut consumer, &catalog);
    let mut reporter = ChannelReporter::new();
    applied(&mut consumer, reporter.full(&report(&[], &[]), &catalog));
    let mut draining = report(&[], &[]);
    draining.draining = true;
    let change = reporter.change(&draining, &catalog);
    assert!(change.host.is_some());
    applied(&mut consumer, change);
    assert!(consumer.state().host().unwrap().draining);
    assert!(reporter.change(&draining, &catalog).host.is_none());
}
