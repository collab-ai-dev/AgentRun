use agentrun_internal_api::models as internal;

use super::*;

#[test]
fn a_holder_is_named_by_the_peer_endpoint_its_incarnation_registered() {
    use agentrun_internal_api::models::{NodePeerEndpoint, NodeRegistrySnapshot};

    let instance = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1));
    let mut admissions = crate::nodes::NodeAdmissions::new();
    admissions.admit(
        agentrun_identity::NodeId::parse("nodea").unwrap(),
        instance,
        std::sync::Arc::from("control-token-a-0123456789"),
    );
    admissions.admit(
        agentrun_identity::NodeId::parse("nodeb").unwrap(),
        instance,
        std::sync::Arc::from("control-token-b-0123456789"),
    );
    let mut stated = crate::testkit::node_record("nodea", instance, "node0001", "node-a.test:8443");
    stated.peer = Some(NodePeerEndpoint {
        endpoint_id: "ab".repeat(32),
        direct_addresses: vec!["10.0.0.1:7443".to_owned()],
    });
    let silent = crate::testkit::node_record("nodeb", instance, "node0002", "node-b.test:8443");
    let table = crate::nodes::NodeTable::new();
    let admissions = std::sync::Arc::new(admissions);
    table.set_admissions(std::sync::Arc::clone(&admissions));
    table.install(
        NodeRegistrySnapshot {
            epoch: "e".to_owned(),
            revision: 1,
            nodes: vec![stated, silent],
        },
        crate::testkit::read_at(1),
    );
    let view = table.view();
    let key = |node: &str| internal::NodeInstanceKey {
        node_id: node.to_owned(),
        instance_uid: instance,
    };
    let holder = peer_holder(&view, &key("nodea"));
    assert_eq!(holder.endpoint_id, "ab".repeat(32));
    assert_eq!(holder.direct_addresses, vec!["10.0.0.1:7443".to_owned()]);
    // A holder that stated no endpoint is named by its node: the target reads the origin.
    let holder = peer_holder(&view, &key("nodeb"));
    assert_eq!(holder.endpoint_id, "nodeb");
    assert!(holder.direct_addresses.is_empty());
    // Another incarnation of the node is not the one that stated the endpoint.
    let mut other = key("nodea");
    other.instance_uid = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(5));
    assert_eq!(peer_holder(&view, &other).endpoint_id, "nodea");
}

#[test]
fn a_node_is_never_its_own_source() {
    let instance = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1));
    let key = |node: &str| internal::NodeInstanceKey {
        node_id: node.to_owned(),
        instance_uid: instance,
    };
    let mut admissions = crate::nodes::NodeAdmissions::new();
    admissions.admit(
        agentrun_identity::NodeId::parse("nodeb").unwrap(),
        instance,
        std::sync::Arc::from("control-token-b-0123456789"),
    );
    let table = crate::nodes::NodeTable::new();
    let admissions = std::sync::Arc::new(admissions);
    table.set_admissions(std::sync::Arc::clone(&admissions));
    table.install(
        internal::NodeRegistrySnapshot {
            epoch: "e".to_owned(),
            revision: 1,
            nodes: vec![crate::testkit::node_record(
                "nodeb",
                instance,
                "node0002",
                "node-b.test:8443",
            )],
        },
        crate::testkit::read_at(1),
    );
    let view = table.view();
    let target = view.nodes().next().unwrap();
    let named = |nodes: &[&str]| -> Vec<internal::PeerHolder> {
        nodes
            .iter()
            .map(|node| peer_holder(&view, &key(node)))
            .collect()
    };
    let mut holders = named(&["nodea", "nodeb", "nodec"]);
    leave_out_itself(&mut holders, target);
    let left: Vec<&str> = holders
        .iter()
        .map(|h| h.instance.node_id.as_str())
        .collect();
    assert_eq!(left, ["nodea", "nodec"]);
    // Itself alone stays: a closure names one holder at least.
    let mut alone = named(&["nodeb"]);
    leave_out_itself(&mut alone, target);
    assert_eq!(alone.len(), 1);
}

#[test]
fn a_checkpoint_only_its_peers_hold_restores_from_a_held_descriptor() {
    let instance = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1));
    let holder = internal::NodeInstanceKey {
        node_id: "nodea".to_owned(),
        instance_uid: instance,
    };
    let root = "sha256:807fc2c0680a9e3b1c9f0427a58aa9e86d00740f3bdf714b5c1f97c31cea3e27";
    let record = internal::InternalArtifactRecord {
        artifact_id: "art1-t0a1b2c3-24ebb526ef4883f3aa2aa5435a50d02d".to_owned(),
        tenant_id: "t0a1b2c3".to_owned(),
        kind: internal::ArtifactKind::Snapshot,
        state: internal::ArtifactState::Sealed,
        manifest_digest: Some(format!("sha256:{}", "1".repeat(64))),
        compatibility_fingerprint: Some("fp".to_owned()),
        cpu_template: Some("T2".to_owned()),
        restore_format: Some(internal::RestoreFormat::default()),
        agent_wire: Some("1.0".to_owned()),
        boot_fingerprint: Some("boot".to_owned()),
        vcpus: Some(2),
        mem_mib: Some(256),
        disk_mib: Some(1024),
        held: Some(internal::PeerHeld::new(
            root.to_owned(),
            vec![holder.clone()],
        )),
        ..internal::InternalArtifactRecord::default()
    };
    let view = crate::nodes::NodeTable::new().view();
    let held = source_of(&record, None, &view).unwrap().held.unwrap();
    assert_eq!(held.artifact_id, record.artifact_id);
    assert_eq!(held.root, root);
    assert_eq!(held.mem_mib, 256);
    assert_eq!(held.holders.len(), 1);
    assert_eq!(held.holders[0].instance, holder);
    // A record that names no peers, or lacks what a restore checks, gives none.
    let unheld = internal::InternalArtifactRecord {
        held: None,
        ..record.clone()
    };
    assert!(source_of(&unheld, None, &view).is_none());
    let partial = internal::InternalArtifactRecord {
        agent_wire: None,
        ..record
    };
    assert!(source_of(&partial, None, &view).is_none());
}

#[test]
fn a_checkpoint_in_the_origin_is_ready_whoever_else_has_it() {
    let view = crate::nodes::NodeTable::new().view();
    let holder = internal::NodeInstanceKey {
        node_id: "nodea".to_owned(),
        instance_uid: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
    };
    let peers = internal::PeerHeld::new("root".to_owned(), vec![holder.clone()]);
    let record = internal::InternalArtifactRecord {
        state: internal::ArtifactState::Sealed,
        manifest_digest: Some("digest".to_owned()),
        compatibility_fingerprint: Some("fp".to_owned()),
        cpu_template: Some("T2".to_owned()),
        restore_format: Some(internal::RestoreFormat::default()),
        agent_wire: Some("1.0".to_owned()),
        boot_fingerprint: Some("boot".to_owned()),
        ready_revision: Some(1),
        durable_locations: vec!["origin".to_owned()],
        held: Some(peers.clone()),
        ..internal::InternalArtifactRecord::default()
    };
    let source = source_of(&record, Some(&peers), &view).unwrap();
    assert_eq!(source.kind, internal::AuthorizedArtifactKind::Ready);
    let ready = source.ready.unwrap();
    assert_eq!(ready.holders.unwrap()[0].instance, holder);
    // Nobody asked for the peers: the origin alone is named.
    let source = source_of(&record, None, &view).unwrap();
    assert!(source.ready.unwrap().holders.is_none());
}
