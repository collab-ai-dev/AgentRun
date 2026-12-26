#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::ObjectDigest;

use super::*;

fn record() -> ProviderInventoryRecord {
    ProviderInventoryRecord {
        generation: 7,
        sequence: 3,
        manifests: vec![ObjectDigest::of_bytes(b"m")],
        truncated: false,
        read_permits: 4,
        buffer_bytes: 1 << 20,
        draining: false,
        sampled_at_ms: 10_000,
        valid_for_secs: 120,
        roots: vec![ObjectDigest::of_bytes(b"r")],
        documents: vec![ObjectDigest::of_bytes(b"d")],
        bindings: [(artifact(), ObjectDigest::of_bytes(b"m"))].into(),
    }
}

fn artifact() -> agentrun_identity::ArtifactId {
    agentrun_identity::ArtifactId::parse("art1-tenant01-01a24c54c214721caed0b9ffaba4d93b").unwrap()
}

fn endpoint() -> NodePeerEndpoint {
    NodePeerEndpoint {
        endpoint_id: "e".repeat(64),
        direct_addresses: vec!["10.0.0.1:7000".to_owned()],
    }
}

#[test]
fn a_valid_record_is_stated_with_the_node_s_endpoint_until_it_expires() {
    let first = stated(&record(), &endpoint(), "node/instance".into(), 10_000).unwrap();
    assert_eq!(first.endpoint_id, "e".repeat(64));
    assert_eq!(first.node_instance, "node/instance");
    assert_eq!(first.direct_addresses, vec!["10.0.0.1:7000".to_owned()]);
    assert_eq!(
        first.manifest_digests,
        vec![ObjectDigest::of_bytes(b"m").as_bytes().to_vec()]
    );
    assert_eq!(
        (first.generation, first.sequence, first.valid_for_secs),
        (7, 3, 120)
    );
    // The roots and documents it holds, and the manifest each root binds its artifact to.
    assert_eq!(
        first.root_manifests,
        vec![ObjectDigest::of_bytes(b"r").as_bytes().to_vec()]
    );
    assert_eq!(
        first.document_digests,
        vec![ObjectDigest::of_bytes(b"d").as_bytes().to_vec()]
    );
    let bound: String = ObjectDigest::of_bytes(b"m")
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(
        first.artifact_bindings,
        [(artifact().to_string(), bound)].into()
    );
    assert!(stated(&record(), &endpoint(), String::new(), 129_999).is_some());
    assert!(stated(&record(), &endpoint(), String::new(), 130_000).is_none());
    // A record of a clock that was turned back since is stated once the clock is near it.
    assert!(stated(&record(), &endpoint(), String::new(), 4_000).is_none());
    assert!(stated(&record(), &endpoint(), String::new(), 6_000).is_some());
    // What is stated reads as it is written.
    assert!(agentrun_fact_wire::RangeProvider::decode(&first).is_ok());
    // A validity past 120 s is cut to it.
    let mut long = record();
    long.valid_for_secs = 600;
    assert!(stated(&long, &endpoint(), String::new(), 130_000).is_none());
}

#[test]
fn the_record_is_read_again_only_when_it_changes() {
    let dir = tempfile::tempdir().unwrap();
    let source = ProviderInventorySource::under(dir.path());
    assert_eq!(source.read(), None);
    let path = dir.path().join(INVENTORY_RECORD);
    std::fs::write(&path, serde_json::to_vec(&record()).unwrap()).unwrap();
    assert_eq!(source.read(), Some(record()));
    std::fs::write(&path, b"not json").unwrap();
    // A record that does not read states none.
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert_eq!(source.read(), None);
}
