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
