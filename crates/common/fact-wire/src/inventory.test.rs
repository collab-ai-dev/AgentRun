use super::*;
use crate::test_support::{self, key, occupancy};

#[test]
fn an_inventory_decodes_and_is_checked_against_the_node_dialled() {
    let wire = test_support::inventory("node-a", 1);
    let inventory = Inventory::decode(&wire, Some(&key("node-a", 1))).unwrap();
    assert_eq!(inventory.key, key("node-a", 1));
    assert_eq!(inventory.traits.domain, DomainId::default_domain());
    assert_eq!(inventory.traits.kind, Some(NodeKind::Hardware));
    assert_eq!(inventory.beat_ms, 5_000);
    assert_eq!(inventory.traits.agent_wire_majors, vec![1]);
    assert_eq!(inventory.traits.memory_backends, vec!["device".to_owned()]);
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
fn an_inventory_past_a_limit_is_refused_whole() {
    fn texts(count: usize) -> Vec<String> {
        (0..count).map(|n| format!("item-{n}")).collect()
    }
    fn providers(count: usize) -> Vec<facts::MountProvider> {
        texts(count)
            .into_iter()
            .map(|name| facts::MountProvider {
                name,
                max_mounts: 1,
                withdrawn: false,
            })
            .collect()
    }
    fn formats(count: usize) -> Vec<facts::RestoreFormat> {
        texts(count)
            .into_iter()
            .map(|family| facts::RestoreFormat {
                family,
                revision: 1,
            })
            .collect()
    }
    type Fill = fn(&mut facts::NodeInventory, usize);
    let lists: [(&str, usize, Fill); 7] = [
        ("capabilities", limits::CAPABILITIES, |wire, count| {
            wire.capabilities = texts(count);
        }),
        ("CPU templates", limits::CPU_TEMPLATES, |wire, count| {
            wire.cpu.as_mut().unwrap().qualified_templates = texts(count);
        }),
        ("restore formats", limits::RESTORE_FORMATS, |wire, count| {
            wire.restore_formats = formats(count);
        }),
        ("agent wires", limits::AGENT_WIRES, |wire, count| {
            wire.agent_wires = vec!["1.0".to_owned(); count];
        }),
        ("mount providers", limits::MOUNT_PROVIDERS, |wire, count| {
            wire.mount_providers = providers(count);
        }),
        ("origins", limits::ORIGINS, |wire, count| {
            wire.origins = texts(count);
        }),
        ("a name", limits::NAME_BYTES, |wire, bytes| {
            wire.origins = vec!["o".repeat(bytes)];
        }),
    ];
    for (what, limit, fill) in lists {
        let mut wire = test_support::inventory("node-a", 1);
        fill(&mut wire, limit);
        assert!(
            Inventory::decode(&wire, None).is_ok(),
            "{what} at the limit"
        );
        fill(&mut wire, limit + 1);
        assert!(Inventory::decode(&wire, None).is_err(), "{what} past it");
    }
    // The catalog.
    let mut wire = test_support::inventory("node-a", 1);
    let catalog = wire.catalog.as_mut().unwrap();
    let last = catalog.descriptors.last().unwrap().clone();
    for n in catalog.descriptors.len()..limits::RESOURCES {
        catalog.descriptors.push(facts::ResourceDescriptor {
            name: format!("extra_{n}"),
            ..last.clone()
        });
    }
    assert!(Inventory::decode(&wire, None).is_ok());
    let catalog = wire.catalog.as_mut().unwrap();
    catalog.descriptors.push(facts::ResourceDescriptor {
        name: "one_more".to_owned(),
        ..last
    });
    assert!(Inventory::decode(&wire, None).is_err());
    // What it sells is what its catalog names.
    let mut wire = test_support::inventory("node-a", 1);
    let sold = wire.allocatable.as_mut().unwrap();
    sold.entries.push(facts::ResourceEntry {
        name: "zeta".to_owned(),
        quantity: 1,
    });
    assert!(Inventory::decode(&wire, None).is_err());
}

#[test]
fn an_occupancy_decodes_by_ordinal_into_name_order() {
    let inventory = Inventory::decode(&test_support::inventory("node-a", 1), None).unwrap();
    let catalog = &inventory.catalog;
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
    assert_eq!(inventory.traits.catalog, expected);
}

#[test]
fn what_nodes_state_alike_is_one_copy() {
    let decode = |wire: &facts::NodeInventory| Inventory::decode(wire, None).unwrap();
    let first = decode(&test_support::inventory("node-a", 1));
    let second = decode(&test_support::inventory("node-b", 7));
    assert!(Arc::ptr_eq(&first.traits, &second.traits));
    assert!(Arc::ptr_eq(&first.catalog, &second.catalog));
    let mut other = test_support::inventory("node-c", 1);
    other.origins.push("gcs-main".to_owned());
    let other = decode(&other);
    assert!(!Arc::ptr_eq(&first.traits, &other.traits));
    assert!(Arc::ptr_eq(&first.catalog, &other.catalog));
}

#[test]
fn mounts_are_counted_in_the_order_the_inventory_names_the_providers() {
    let mut wire = test_support::inventory("node-a", 1);
    let provider = |name: &str| facts::MountProvider {
        name: name.to_owned(),
        max_mounts: 8,
        withdrawn: false,
    };
    wire.mount_providers = vec![provider("nfs"), provider("fuse"), provider("s3")];
    let inventory = Inventory::decode(&wire, None).unwrap();
    let names: Vec<&str> = inventory
        .traits
        .mounts
        .iter()
        .map(|provider| provider.name.as_str())
        .collect();
    assert_eq!(names, ["fuse", "nfs", "s3"]);
    assert_eq!(inventory.mounts_held(&[1, 2, 3]), [2, 1, 3]);
    assert_eq!(inventory.mounts_held(&[1]), [0, 1, 0]);
    assert!(inventory.mounts_held(&[]).is_empty());
}

/// A node nothing is ever placed on, without a word why, is worse than one that is refused with
/// its reason.
#[test]
fn an_inventory_that_leaves_out_its_cpu_or_contradicts_itself_is_refused_with_the_reason() {
    type Edit = fn(&mut facts::NodeInventory);
    let cases: [(&str, Edit); 5] = [
        ("no CPU part", |wire| wire.cpu = None),
        ("no current template", |wire| {
            wire.cpu.as_mut().unwrap().current_template.clear();
        }),
        ("a memory backend both served and withdrawn", |wire| {
            wire.withdrawn_memory_backends = wire.memory_backends.clone();
        }),
        ("a root realization both served and withdrawn", |wire| {
            wire.withdrawn_root_realizations = wire.root_realizations.clone();
        }),
        ("node tag", |wire| wire.node_tag.clear()),
    ];
    for (reason, edit) in cases {
        let mut wire = crate::test_support::inventory("node-a", 1);
        assert!(Inventory::decode(&wire, None).is_ok());
        edit(&mut wire);
        let error = Inventory::decode(&wire, None).unwrap_err().to_string();
        assert!(error.contains(reason), "{reason}: {error}");
    }
}

#[test]
fn a_malformed_identity_of_the_node_is_refused_by_the_name_of_its_field() {
    type Edit = fn(&mut facts::NodeInventory);
    let cases: [(&str, Edit); 6] = [
        ("inventory incarnation", |wire| {
            wire.instance_uid = "0190f1e2d3c44a5b8c6d7e8f90a1b2c3".to_owned();
        }),
        ("inventory incarnation", |wire| wire.instance_uid.clear()),
        ("inventory node", |wire| wire.node_id = "Node-A".to_owned()),
        ("node tag", |wire| wire.node_tag.clear()),
        ("node tag", |wire| wire.node_tag = "N0DE0001".to_owned()),
        ("node tag", |wire| wire.node_tag = "n0de001".to_owned()),
    ];
    for (field, edit) in cases {
        let mut wire = test_support::inventory("node-a", 1);
        edit(&mut wire);
        let error = Inventory::decode(&wire, None).unwrap_err();
        assert!(format!("{error:?}").contains(field), "{field}: {error:?}");
    }
}

#[test]
fn memory_backends_and_roots_are_read_as_sets_of_known_names() {
    let read = |backends: &[i32], roots: &[i32]| {
        let mut wire = test_support::inventory("node-a", 1);
        wire.memory_backends = backends.to_vec();
        wire.root_realizations = roots.to_vec();
        Inventory::decode(&wire, None).map(|inventory| {
            let traits = &inventory.traits;
            (
                traits.memory_backends.clone(),
                traits.root_realizations.clone(),
            )
        })
    };
    let backend = |name: &str| crate::convert::wire_memory_backend(name).unwrap();
    let root = |name: &str| crate::convert::wire_root_realization(name).unwrap();
    assert_eq!(read(&[], &[]).unwrap(), (vec![], vec![]));
    assert_eq!(
        read(&[backend("device")], &[root("served")]).unwrap(),
        (vec!["device".to_owned()], vec!["served".to_owned()])
    );
    let both = [root("served"), root("assembled")];
    let names = vec!["assembled".to_owned(), "served".to_owned()];
    assert_eq!(read(&[], &both).unwrap().1, names);
    // A name twice is one member of a set.
    assert_eq!(read(&[], &[both, both].concat()).unwrap().1, names);
    for unknown in [0, 9, -1] {
        assert!(read(&[unknown], &[]).is_err(), "{unknown}");
        assert!(read(&[], &[unknown]).is_err(), "{unknown}");
    }
}
