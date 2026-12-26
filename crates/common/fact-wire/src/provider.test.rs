use super::*;

fn stated() -> facts::RangeProviderInventory {
    facts::RangeProviderInventory {
        endpoint_id: "e".repeat(64),
        node_instance: "node-a/1".to_owned(),
        direct_addresses: vec!["10.0.0.1:7000".to_owned()],
        generation: 3,
        sequence: 4,
        manifest_digests: vec![vec![7; 32], vec![1; 32]],
        available_read_permits: 2,
        available_buffer_bytes: 1 << 20,
        sampled_at_ms: 100_000,
        valid_for_secs: 120,
        root_manifests: vec![vec![8; 32]],
        document_digests: vec![vec![9; 32]],
        artifact_bindings: [("art1-a".to_owned(), "0f".repeat(32))].into(),
        ..facts::RangeProviderInventory::default()
    }
}

#[test]
fn a_statement_is_read_whole() {
    let read = RangeProvider::decode(&stated()).unwrap();
    assert_eq!(read.manifests, [[1; 32], [7; 32]].into());
    assert_eq!(read.roots, [[8; 32]].into());
    assert_eq!(read.documents, [[9; 32]].into());
    assert_eq!(read.bindings, [("art1-a".to_owned(), [15; 32])].into());
    assert_eq!((read.generation, read.sequence), (3, 4));
    assert_eq!(read.valid_until_ms(), 220_000);
}

#[test]
fn each_malformed_statement_is_refused_by_the_name_of_its_field() {
    type Edit = fn(&mut facts::RangeProviderInventory);
    let numbered = |count: u32| -> Vec<Vec<u8>> {
        (0..count).map(|n| [n.to_be_bytes(); 8].concat()).collect()
    };
    let mut full = stated();
    full.manifest_digests = numbered(1_024);
    assert_eq!(RangeProvider::decode(&full).unwrap().manifests.len(), 1_024);
    full.manifest_digests = numbered(1_025);
    let error = RangeProvider::decode(&full).unwrap_err().to_string();
    assert!(error.contains("provider manifests"), "{error}");

    let cases: [(&str, Edit); 12] = [
        ("provider manifests", |wire| {
            wire.manifest_digests[1] = vec![1; 5]
        }),
        ("provider manifests", |wire| {
            wire.manifest_digests[1] = vec![7; 32]
        }),
        ("provider roots", |wire| {
            wire.root_manifests.push(vec![8; 32])
        }),
        ("provider documents", |wire| {
            wire.document_digests.push(Vec::new())
        }),
        ("provider bindings", |wire| {
            wire.artifact_bindings
                .insert("art1-b".to_owned(), "0F".repeat(32));
        }),
        ("provider bindings", |wire| {
            wire.artifact_bindings
                .insert(String::new(), "0f".repeat(32));
        }),
        ("provider addresses", |wire| {
            wire.direct_addresses = vec!["10.0.0.1:7000".to_owned(); 33];
        }),
        ("provider endpoint", |wire| wire.endpoint_id.clear()),
        ("provider validity", |wire| wire.valid_for_secs = 0),
        ("provider validity", |wire| wire.valid_for_secs = 121),
        ("provider inventory", |wire| wire.generation = 0),
        ("provider inventory", |wire| wire.sequence = 0),
    ];
    for (field, edit) in cases {
        let mut wire = stated();
        edit(&mut wire);
        let error = RangeProvider::decode(&wire).unwrap_err().to_string();
        assert!(error.contains(field), "{field}: {error}");
    }
}

#[test]
fn a_statement_from_a_clock_that_runs_ahead_does_not_hold() {
    let read = RangeProvider::decode(&stated()).unwrap();
    assert!(!read.is_fresh(100_000 - 6_000), "sampled 6 s ahead");
    assert!(read.is_fresh(100_000 - 4_000), "sampled 4 s ahead");
    assert!(read.is_fresh(219_999));
    assert!(!read.is_fresh(220_000));
    assert!(!fresh(i64::MAX, 120, 0) && !fresh(0, 120, i64::MAX));
}
