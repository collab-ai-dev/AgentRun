#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn inventory(catalog: &CatalogIndex, revision: u64) -> facts::NodeInventory {
    facts::NodeInventory {
        version: Some(agentrun_fact_wire::common::v1::ContractVersion { major: 1, minor: 0 }),
        node_tag: agentrun_identity::NodeTag::from_value(1)
            .unwrap()
            .to_string(),
        beat_interval_secs: 5,
        node_id: "node1".to_owned(),
        instance_uid: agentrun_identity::InstanceId::from_uuid(agentrun_identity::Uuid::now_v7())
            .to_string(),
        inventory_revision: revision,
        catalog: Some(catalog.wire().clone()),
        cpu: Some(facts::NodeCpu {
            current_template: "t2".to_owned(),
            qualified_templates: Vec::new(),
        }),
        ..facts::NodeInventory::default()
    }
}

#[test]
fn a_reading_that_says_the_same_keeps_the_shared_values() {
    let catalog = Arc::new(CatalogIndex::standard(3).unwrap());
    let publisher = StatePublisher::new(Arc::clone(&catalog));
    let inventory = inventory(&catalog, 1);
    let reading = |mounts: Vec<u32>, inventory: &facts::NodeInventory| Reading {
        vitals: Vitals::of(None, Vec::new(), mounts, None),
        inventory: inventory.clone(),
    };
    let kept = || {
        let building = publisher.building.lock();
        (
            building.vitals.clone().unwrap(),
            building.stated.clone().unwrap(),
        )
    };
    publisher.keep(reading(vec![1], &inventory)).unwrap();
    let first = kept();
    publisher.keep(reading(vec![1], &inventory)).unwrap();
    let same = kept();
    assert!(Arc::ptr_eq(&first.0, &same.0));
    assert!(Arc::ptr_eq(&first.1.inventory, &same.1.inventory));
    assert!(Arc::ptr_eq(&first.1.traits, &same.1.traits));

    // The vitals moved, the inventory did not.
    publisher.keep(reading(vec![2], &inventory)).unwrap();
    let moved = kept();
    assert!(!Arc::ptr_eq(&first.0, &moved.0));
    assert!(Arc::ptr_eq(&first.1.inventory, &moved.1.inventory));

    let mut later = inventory;
    later.inventory_revision = 2;
    publisher.keep(reading(vec![2], &later)).unwrap();
    let stated = kept();
    assert!(Arc::ptr_eq(&moved.0, &stated.0));
    assert_eq!(stated.1.inventory.inventory_revision, 2);
}
