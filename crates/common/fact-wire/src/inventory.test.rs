use super::*;
use crate::test_support::{self, key, occupancy};

#[test]
fn an_inventory_decodes_and_is_checked_against_the_node_dialled() {
    let wire = test_support::inventory("node-a", 1);
    let inventory = Inventory::decode(&wire, Some(&key("node-a", 1))).unwrap();
    assert_eq!(inventory.key, key("node-a", 1));
    assert_eq!(inventory.domain, DomainId::default_domain());
    assert_eq!(inventory.kind, Some(NodeKind::Hardware));
    assert_eq!(inventory.beat_ms, 5_000);
    assert_eq!(inventory.agent_wire_majors, vec![1]);
    assert_eq!(inventory.memory_backends, vec!["device".to_owned()]);
    assert_eq!(inventory.catalog.len(), 5);
    assert_eq!(inventory.allocatable.get("vcpu"), 64_000);
    assert!(Inventory::decode(&wire, Some(&key("node-b", 1))).is_err());
    assert!(Inventory::decode(&wire, Some(&key("node-a", 2))).is_err());
}

#[test]
fn another_major_and_bad_fields_are_refused() {
    let mut wire = test_support::inventory("node-a", 1);
    wire.version = Some(crate::common::v1::ContractVersion { major: 2, minor: 0 });
    assert!(Inventory::decode(&wire, None).is_err());
    let mut wire = test_support::inventory("node-a", 1);
    wire.version = None;
    assert!(Inventory::decode(&wire, None).is_err());
    let mut wire = test_support::inventory("node-a", 1);
    wire.beat_interval_secs = 0;
    assert!(Inventory::decode(&wire, None).is_err());
    let mut wire = test_support::inventory("node-a", 1);
    wire.agent_wires = vec!["one".to_owned()];
    assert!(Inventory::decode(&wire, None).is_err());
    let mut wire = test_support::inventory("node-a", 1);
    wire.catalog.as_mut().unwrap().descriptors[1].name = "sandbox".to_owned();
    assert!(Inventory::decode(&wire, None).is_err());
    let mut wire = test_support::inventory("node-a", 1);
    wire.catalog.as_mut().unwrap().descriptors[0].unit = 0;
    assert!(Inventory::decode(&wire, None).is_err());
    let mut wire = test_support::inventory("node-a", 1);
    wire.catalog = None;
    assert!(Inventory::decode(&wire, None).is_err());
    let mut wire = test_support::inventory("node-a", 1);
    wire.mount_providers.push(wire.mount_providers[0].clone());
    assert!(Inventory::decode(&wire, None).is_err());
}

#[test]
fn an_occupancy_decodes_by_ordinal_into_name_order() {
    let catalog = Inventory::decode(&test_support::inventory("node-a", 1), None)
        .unwrap()
        .catalog;
    // Ordinals: sandbox 0, vcpu 1, memory 2, disk 3, native_network_slots 4.
    let vector = catalog
        .vector(Some(&occupancy(&[(0, 1), (1, 2_000), (2, 64), (4, 1)])))
        .unwrap();
    let names: Vec<&str> = vector.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        vec!["memory", "native_network_slots", "sandbox", "vcpu"]
    );
    assert_eq!(vector.get("vcpu"), 2_000);
    assert!(catalog.vector(None).unwrap().is_empty());
    assert!(catalog.vector(Some(&occupancy(&[(5, 1)]))).is_err());
    assert!(catalog.vector(Some(&occupancy(&[(1, 1), (1, 1)]))).is_err());
    assert_eq!(catalog.name(2).unwrap().as_str(), "memory");
    assert!(catalog.name(9).is_err());
    // The catalog's meanings are the shared function's.
    let mut expected: Vec<_> = agentrun_scheduling::standard_catalog()
        .unwrap()
        .iter()
        .map(|descriptor| descriptor.meaning().unwrap())
        .collect();
    expected.sort();
    assert_eq!(catalog.meanings(), expected.as_slice());
}
