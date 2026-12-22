#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{NodeId, NodeTag, Uuid};

use super::*;
use crate::nodes::StatedPeer;

fn entry(n: u8) -> NodeEntry {
    NodeEntry {
        node_id: NodeId::parse(&format!("node-{n}")).unwrap(),
        instance: Uuid::from_bytes([n; 16]),
        tag: NodeTag::parse(&format!("node{n:04}")).unwrap(),
        control_origin: String::new(),
        data_plane_address: String::new(),
        fact_address: None,
        peer: Some(StatedPeer {
            endpoint_id: format!("{n:064x}"),
            direct_addresses: vec![format!("10.0.0.{n}:7000")],
        }),
        restore_format: None,
        cpu_templates: Vec::new(),
        kind: None,
        memory_bytes: 0,
    }
}

fn inventory(n: u8, manifests: &[[u8; 32]]) -> Arc<RangeInventory> {
    Arc::new(RangeInventory {
        key: key_of(&entry(n)),
        manifests: manifests.iter().copied().collect(),
        roots: Default::default(),
        documents: Default::default(),
        bindings: Default::default(),
        read_permits: 4,
        buffer_bytes: 1 << 20,
        draining: false,
        generation: 1,
        sequence: 2,
        valid_until_ms: 100_000,
    })
}

fn interest(digest: [u8; 32]) -> internal::RangeDiscoveryInterest {
    internal::RangeDiscoveryInterest {
        publication_root: false,
        blob_document: false,
        artifact_id: None,
        manifest_digest: digest.iter().map(|b| format!("{b:02x}")).collect(),
        tenant_id: None,
        blob: "blob".to_owned(),
        operation_id: None,
    }
}

fn hinted(coverage: &internal::RangeDiscoveryCoverage) -> Vec<String> {
    coverage
        .providers
        .iter()
        .map(|hint| hint.identity.endpoint_id.clone())
        .collect()
}

#[test]
fn an_interest_is_answered_with_the_peers_whose_inventory_holds_it_less_the_caller() {
    let (wanted, other) = ([1u8; 32], [2u8; 32]);
    let nodes = vec![entry(1), entry(2), entry(3)];
    let mut draining = inventory(3, &[wanted]);
    Arc::make_mut(&mut draining).draining = true;
    let inventories = vec![
        inventory(1, &[wanted]),
        inventory(2, &[wanted, other]),
        draining,
    ];
    let caller = key_of(&entry(1));
    let answer = hints(
        &[interest(wanted), interest([9; 32])],
        &inventories,
        &nodes,
        &caller,
        10_000,
        0,
    );
    assert_eq!(answer.len(), 2);
    assert_eq!(hinted(&answer[0]), vec![format!("{:064x}", 2)]);
    let hint = &answer[0].providers[0];
    assert_eq!(hint.direct_addresses, vec!["10.0.0.2:7000".to_owned()]);
    assert_eq!(
        hint.identity.node_instance_key,
        format!("node-2/{}", entry(2).instance)
    );
    // A hint expires with its statement, at most 125 s ahead.
    assert_eq!(hint.expires_at_unix_seconds, 100);
    assert!(answer[1].providers.is_empty());
    // A statement past its validity, or one with no room, hints nothing.
    assert!(
        hints(
            &[interest(wanted)],
            &inventories,
            &nodes,
            &caller,
            100_000,
            0
        )[0]
        .providers
        .is_empty()
    );
    let mut full = inventory(2, &[wanted]);
    Arc::make_mut(&mut full).read_permits = 0;
    assert!(
        hints(&[interest(wanted)], &[full], &nodes, &caller, 10_000, 0)[0]
            .providers
            .is_empty()
    );
}

#[test]
fn at_most_eight_are_hinted_and_equal_providers_take_turns() {
    let wanted = [1u8; 32];
    let nodes: Vec<NodeEntry> = (1..=10).map(entry).collect();
    let inventories: Vec<Arc<RangeInventory>> = (1..=10).map(|n| inventory(n, &[wanted])).collect();
    let caller = key_of(&entry(11));
    let first = hints(&[interest(wanted)], &inventories, &nodes, &caller, 0, 0);
    let second = hints(&[interest(wanted)], &inventories, &nodes, &caller, 0, 1);
    assert_eq!(first[0].providers.len(), MAX_HINTS);
    assert_ne!(hinted(&first[0])[0], hinted(&second[0])[0]);
}

#[test]
fn a_root_and_a_document_are_hinted_from_the_lists_that_hold_them_and_a_provider_bound_elsewhere_is_not()
 {
    let (manifest, root, document, elsewhere) = ([1u8; 32], [2u8; 32], [3u8; 32], [4u8; 32]);
    let artifact = "art1-tenant01-01a24c54c214721caed0b9ffaba4d93b".to_owned();
    let nodes = vec![entry(1), entry(2), entry(3), entry(4)];
    let mut holder = inventory(2, &[manifest]);
    Arc::make_mut(&mut holder).roots.insert(root);
    Arc::make_mut(&mut holder).documents.insert(document);
    Arc::make_mut(&mut holder)
        .bindings
        .insert(artifact.clone(), manifest);
    let mut rebound = inventory(3, &[manifest]);
    Arc::make_mut(&mut rebound)
        .bindings
        .insert(artifact.clone(), elsewhere);
    let unbound = inventory(4, &[manifest]);
    let inventories = vec![holder, rebound, unbound];
    let caller = key_of(&entry(1));
    let mut of_root = interest(root);
    of_root.publication_root = true;
    let mut of_document = interest(document);
    of_document.blob_document = true;
    let mut of_artifact = interest(manifest);
    of_artifact.artifact_id = Some(artifact);
    let answer = hints(
        &[of_root, of_document, of_artifact, interest(manifest)],
        &inventories,
        &nodes,
        &caller,
        10_000,
        0,
    );
    assert_eq!(hinted(&answer[0]), vec![format!("{:064x}", 2)]);
    assert!(answer[0].publication_root);
    assert_eq!(hinted(&answer[1]), vec![format!("{:064x}", 2)]);
    assert!(answer[1].blob_document);
    // The provider whose root binds the artifact to another manifest is not hinted for it; one
    // with no binding of the artifact is.
    let mut bound = hinted(&answer[2]);
    bound.sort();
    assert_eq!(bound, vec![format!("{:064x}", 2), format!("{:064x}", 4)]);
    // An interest that names no artifact is hinted every holder.
    assert_eq!(hinted(&answer[3]).len(), 3);
}
