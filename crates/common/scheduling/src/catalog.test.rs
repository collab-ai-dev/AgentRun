use super::*;

#[test]
fn the_canonical_form_is_sorted_compact_json() {
    let catalog = standard_catalog().unwrap();
    let vcpu = &catalog[1];
    assert_eq!(
        String::from_utf8(vcpu.canonical_bytes().unwrap()).unwrap(),
        "{\"accounting\":\"reserve_limit\",\"allocation\":\"divisible_scalar\",\
         \"capacity_family\":\"cpu\",\"name\":\"vcpu\",\"profile_revision\":2,\
         \"quantum\":1000,\"unit\":\"millicores\"}"
    );
}

#[test]
fn the_standard_catalog_names_the_five_resources_in_order() {
    let names: Vec<String> = standard_catalog()
        .unwrap()
        .into_iter()
        .map(|descriptor| descriptor.name.as_str().to_owned())
        .collect();
    assert_eq!(
        names,
        vec!["sandbox", "vcpu", "memory", "disk", "native_network_slots"]
    );
}

#[test]
fn digests_differ_by_any_field_and_are_stable() {
    let catalog = standard_catalog().unwrap();
    let memory = catalog[2].clone();
    assert_eq!(memory.digest().unwrap(), memory.clone().digest().unwrap());
    let mut other = memory.clone();
    other.quantum = 4_096;
    assert_ne!(memory.digest().unwrap(), other.digest().unwrap());
    let mut other = memory.clone();
    other.accounting = AccountingPolicy::ReserveMax;
    assert_ne!(memory.digest().unwrap(), other.digest().unwrap());
    let digests: std::collections::BTreeSet<[u8; 32]> = catalog
        .iter()
        .map(|descriptor| descriptor.digest().unwrap())
        .collect();
    assert_eq!(digests.len(), catalog.len());
}

#[test]
fn a_catalog_agrees_only_with_equal_meanings() {
    let mut catalog: Vec<ResourceMeaning> = standard_catalog()
        .unwrap()
        .iter()
        .map(|descriptor| descriptor.meaning().unwrap())
        .collect();
    catalog.sort();
    let wanted = vec![catalog[0].clone(), catalog[3].clone()];
    assert!(catalog_agrees(&catalog, &wanted));
    assert!(catalog_agrees(&catalog, &[]));
    let mut changed = catalog[1].clone();
    changed.descriptor_digest[0] ^= 1;
    assert!(!catalog_agrees(&catalog, &[changed]));
    let unknown = ResourceMeaning {
        name: ResourceName::parse("gpu").unwrap(),
        descriptor_digest: [0; 32],
    };
    assert!(!catalog_agrees(&catalog, &[unknown]));
}

#[test]
fn a_descriptor_is_validated() {
    let mut descriptor = standard_catalog().unwrap()[0].clone();
    descriptor.quantum = 0;
    assert!(descriptor.clone().validate().is_err());
    descriptor.quantum = 1;
    descriptor.capacity_family.clear();
    assert!(descriptor.validate().is_err());
}

/// The digest is a contract between processes built apart: worked out here from the canonical
/// form, outside this crate.
#[test]
fn a_descriptor_s_digest_is_the_sha256_of_its_canonical_form() {
    let vcpu = &standard_catalog().unwrap()[1];
    let digest: String = vcpu
        .digest()
        .unwrap()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(
        digest,
        "1f6aa3007268d46fe424db6aa178051dff5dbc78c4269fb9d919748c54d7be1d"
    );
}

/// A digest that skipped a field would let two nodes disagree in silence.
#[test]
fn every_field_of_a_descriptor_is_in_its_digest() {
    let vcpu = standard_catalog().unwrap()[1].clone();
    let changed = [
        ResourceDescriptor {
            name: ResourceName::parse("vcpus").unwrap(),
            ..vcpu.clone()
        },
        ResourceDescriptor {
            unit: ResourceUnit::Count,
            ..vcpu.clone()
        },
        ResourceDescriptor {
            quantum: 100,
            ..vcpu.clone()
        },
        ResourceDescriptor {
            capacity_family: "threads".to_owned(),
            ..vcpu.clone()
        },
        ResourceDescriptor {
            allocation: AllocationModel::IntegralScalar,
            ..vcpu.clone()
        },
        ResourceDescriptor {
            accounting: AccountingPolicy::ReserveRequest,
            ..vcpu.clone()
        },
    ];
    let digests: std::collections::BTreeSet<[u8; 32]> = changed
        .iter()
        .chain([&vcpu])
        .map(|descriptor| descriptor.digest().unwrap())
        .collect();
    assert_eq!(digests.len(), changed.len() + 1);
}

/// One physical budget is sold under one name: two would sell it twice.
#[test]
fn the_standard_catalog_sells_each_budget_once() {
    let catalog = standard_catalog().unwrap();
    let families: std::collections::BTreeSet<&str> = catalog
        .iter()
        .map(|descriptor| descriptor.capacity_family.as_str())
        .collect();
    assert_eq!(families.len(), catalog.len());
}

#[test]
fn a_disagreement_names_its_resource() {
    let mut catalog = standard_meanings([SANDBOX, VCPU, MEMORY, DISK]).unwrap();
    catalog.sort();
    let given = standard_meanings([VCPU, MEMORY]).unwrap();
    let read = |asked: &[&'static str], given: &[ResourceMeaning]| {
        disagreement(&catalog, asked.iter().copied(), given).map(str::to_owned)
    };
    assert_eq!(read(&[VCPU, MEMORY], &given), None);
    assert_eq!(read(&[], &[]), None);
    // One asked for with no meaning, and a meaning of one not asked for.
    assert_eq!(read(&[VCPU, MEMORY, DISK], &given).as_deref(), Some(DISK));
    assert_eq!(read(&[VCPU], &given).as_deref(), Some(MEMORY));
    // One the node reads otherwise, and one it does not sell.
    let mut other = given.clone();
    other[1].descriptor_digest[0] ^= 1;
    assert_eq!(read(&[VCPU, MEMORY], &other).as_deref(), Some(MEMORY));
    let network = standard_meanings([NATIVE_NETWORK_SLOTS]).unwrap();
    assert_eq!(
        read(&[NATIVE_NETWORK_SLOTS], &network).as_deref(),
        Some(NATIVE_NETWORK_SLOTS)
    );
}

/// Two processes that built the catalog apart agree on every meaning, in either direction and
/// whatever the order each states it in.
#[test]
fn catalogs_built_apart_agree() {
    let sorted = |names: [&str; 5]| {
        let mut meanings = standard_meanings(names).unwrap();
        meanings.sort();
        meanings
    };
    let one = sorted([SANDBOX, VCPU, MEMORY, DISK, NATIVE_NETWORK_SLOTS]);
    let other = sorted([NATIVE_NETWORK_SLOTS, DISK, MEMORY, VCPU, SANDBOX]);
    assert!(catalog_agrees(&one, &other) && catalog_agrees(&other, &one));
    assert!(standard_meanings(["gpu"]).unwrap().is_empty());
}
