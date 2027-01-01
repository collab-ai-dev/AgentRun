#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::Ordering;

use agentrun_error::ErrorExt as _;
use agentrun_identity::{ArtifactId, SandboxId};
use agentrun_internal_api::models as internal;
use agentrun_network_policy::MAX_DOCUMENT_BYTES;
use agentrun_node_store::SandboxRole;
use serde_json::json;

use super::{NETWORK_POLICY, read, write};
use crate::error::EngineError;
use crate::policies::PolicyCatalog;
use crate::testing::{FakeNode, mutation, sandbox};
use crate::{NetworkBinding, PauseRequest, SnapshotRequest, StartOptions, StatedNetwork};

/// An inline policy that allows one range.
fn document() -> internal::NetworkPolicyDocument {
    serde_json::from_value(json!({
        "allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": ["10.0.0.0/8"]}]},
        "deny": []
    }))
    .unwrap()
}

/// A node whose network serves, and hands its runs over.
fn node() -> FakeNode {
    let node = FakeNode::new();
    node.network.transfers.store(true, Ordering::Release);
    node
}

fn snapshot(node: &FakeNode, id: SandboxId) -> ArtifactId {
    let snapshot = SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    node.engine().snapshot(id, snapshot).unwrap().artifact_id
}

/// The digest of [`document`] and its canonical bytes.
fn canonical() -> (String, Vec<u8>) {
    let policy = crate::policies::canonical(&document()).unwrap();
    (
        policy.digest().to_string(),
        policy.canonical_bytes().as_bytes().to_vec(),
    )
}

/// A sandbox of `node` that runs under [`document`], as its caller states it.
fn running(node: &FakeNode) -> SandboxId {
    let id = sandbox();
    let packet = internal::NetworkInspectionProfile::Packet;
    let bound = node
        .policies
        .bind_inline(Some(&document()), packet, None)
        .unwrap();
    let digest = bound.effective.to_string();
    let options = StartOptions {
        network: Some(NetworkBinding {
            stated: Some(StatedNetwork(json!({
                "egress_mode": "native",
                "policy_digest": digest,
                "required_capabilities": [],
                "adapter_profile_version": 1,
                "inspection": "packet",
                "policy": {"mandatory_epoch": 0, "restrictions": [],
                    "inline_digest": canonical().0},
                "binding_revision": 1,
            }))),
            policy_digest: digest,
        }),
        ..StartOptions::default()
    };
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    id
}

/// What the checkpoint `artifact` carries, and whether its sealed layout names it.
fn carried(node: &FakeNode, artifact: &ArtifactId) -> (Option<Vec<u8>>, bool) {
    let record = node.engine().checkpoint_record(artifact).unwrap();
    let layout = record.layout.unwrap();
    let named = layout.iter().any(|(name, _)| name == NETWORK_POLICY);
    (node.engine().carried_policy(artifact).unwrap(), named)
}

#[test]
fn a_checkpoint_carries_the_inline_policy_of_its_run() {
    let node = node();
    let (digest, bytes) = canonical();
    let id = running(&node);
    let captured = snapshot(&node, id);
    assert_eq!(carried(&node, &captured), (Some(bytes.clone()), true));
    let pause = PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    node.engine().pause(id, pause).unwrap();
    let paused = node.engine().get(id).unwrap().checkpoint().unwrap();
    assert_eq!(carried(&node, &paused), (Some(bytes.clone()), true));

    // The bytes give the policy to a node that never held it, under their own digest alone.
    let elsewhere = PolicyCatalog::in_memory();
    elsewhere.insert_canonical(&digest, &bytes).unwrap();
    assert!(elsewhere.content_of(&digest).is_some());
    let other = format!("sha256:{}", "ab".repeat(32));
    elsewhere.insert_canonical(&other, &bytes).unwrap_err();
    assert!(elsewhere.content_of(&other).is_none());

    // A run under no inline policy leaves no file.
    let plain = node.create();
    let captured = snapshot(&node, plain);
    assert_eq!(carried(&node, &captured), (None, false));
}

#[test]
fn a_policy_nobody_holds_and_a_build_s_are_not_carried() {
    let node = node();
    let id = running(&node);
    let view = node.engine().get(id).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(NETWORK_POLICY);

    write(dir.path(), view.entry(), None).unwrap();
    let empty = PolicyCatalog::in_memory();
    write(dir.path(), view.entry(), Some(&empty)).unwrap();
    let mut build = view.entry().clone();
    build.record.role = Some(SandboxRole::Build);
    write(dir.path(), &build, Some(&node.policies)).unwrap();
    assert!(!path.exists());

    write(dir.path(), view.entry(), Some(&node.policies)).unwrap();
    assert_eq!(read(dir.path()).unwrap(), Some(canonical().1));
    // A file no policy can have is refused before it is held in memory whole.
    std::fs::write(&path, vec![0; MAX_DOCUMENT_BYTES + 1]).unwrap();
    let refused = read(dir.path()).unwrap_err();
    assert!(
        matches!(refused, EngineError::ArtifactUnavailable { .. }),
        "{:?}",
        refused.status_code()
    );
}
