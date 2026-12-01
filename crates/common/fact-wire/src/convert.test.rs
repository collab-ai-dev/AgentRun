use super::*;

fn vector(entries: &[(&str, u64)]) -> ResourceVector {
    ResourceVector::of(entries).unwrap()
}

#[test]
fn resource_vectors_cross_the_wire_sorted() {
    let request = vector(&[("vcpu", 2_000), ("memory", 512), ("sandbox", 1)]);
    let wire = wire_resource_vector(&request);
    assert_eq!(wire.entries[0].name, "memory");
    assert_eq!(resource_vector(Some(&wire)).unwrap(), request);
    assert!(resource_vector(None).unwrap().is_empty());
    let mut unsorted = wire.clone();
    unsorted.entries.swap(0, 1);
    assert!(resource_vector(Some(&unsorted)).is_err());
    let mut bad = wire;
    bad.entries[0].name = "Memory".to_owned();
    assert!(resource_vector(Some(&bad)).is_err());
}

#[test]
fn backends_and_realizations_round_trip_by_name() {
    let device = wire_memory_backend("device").unwrap();
    assert_eq!(memory_backend_name(device).unwrap(), "device");
    for name in ["served", "assembled"] {
        let value = wire_root_realization(name).unwrap();
        assert_eq!(root_realization_name(value).unwrap(), name);
    }
    assert!(memory_backend_name(0).is_err());
    assert!(root_realization_name(0).is_err());
    assert!(wire_memory_backend("disk").is_err());
    assert!(wire_root_realization("lazy").is_err());
}
