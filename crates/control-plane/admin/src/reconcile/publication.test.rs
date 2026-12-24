use agentrun_internal_api::models::{
    ArtifactManifest, NodeInstanceKey, NodePublicationFailure, NodePublicationPhase,
    NodePublicationStatus, ObjectCopyRef, RestoreFormat,
};

use super::*;

fn status(phase: NodePublicationPhase) -> NodePublicationStatus {
    NodePublicationStatus {
        artifact_id: "a1".to_owned(),
        phase,
        manifest: Some(ArtifactManifest::default()),
        manifest_digest: Some("sha256:00".to_owned()),
        durable_location: Some("origin://o/roots/x".to_owned()),
        object_digests: vec!["sha256:01".to_owned()],
        copies: Some(vec![ObjectCopyRef::new(
            "sha256:01".to_owned(),
            "c1".to_owned(),
        )]),
        object_count: Some(1),
        ..NodePublicationStatus::default()
    }
}

#[test]
fn a_published_status_becomes_a_ready_request() {
    let ready = judge(&status(NodePublicationPhase::Published))
        .unwrap()
        .unwrap();
    assert_eq!(
        ready.durable_locations,
        vec!["origin://o/roots/x".to_owned()]
    );
    assert_eq!(ready.object_digests.len(), 1);
    assert_eq!((ready.copies.len(), ready.object_count), (1, 1));
}

#[test]
fn a_published_status_without_its_copies_fails() {
    let mut s = status(NodePublicationPhase::Published);
    s.copies = None;
    assert!(judge(&s).unwrap().is_err());
    let mut s = status(NodePublicationPhase::Published);
    s.object_count = None;
    assert!(judge(&s).unwrap().is_err());
}

#[test]
fn a_published_status_without_its_location_fails() {
    let mut s = status(NodePublicationPhase::Published);
    s.durable_location = None;
    assert!(judge(&s).unwrap().is_err());
}

#[test]
fn a_failed_or_cancelled_publication_says_why() {
    let mut s = status(NodePublicationPhase::Failed);
    s.failure = Some(NodePublicationFailure {
        reason: "origin refused".to_owned(),
        ..NodePublicationFailure::default()
    });
    assert_eq!(judge(&s).unwrap().unwrap_err(), "origin refused");
    assert!(
        judge(&status(NodePublicationPhase::Cancelled))
            .unwrap()
            .is_err()
    );
}

#[test]
fn a_publication_in_progress_waits() {
    for phase in [
        NodePublicationPhase::LocalCheckpointSealed,
        NodePublicationPhase::Encoding,
        NodePublicationPhase::Encoded,
        NodePublicationPhase::Uploading,
    ] {
        assert!(judge(&status(phase)).is_none());
    }
}

/// The store checks a restore against what the seal says of the checkpoint, so every field is the
/// descriptor's own.
#[test]
fn a_seal_says_of_a_checkpoint_what_its_node_said() {
    let origin = NodeInstanceKey::new(
        "n1".to_owned(),
        agentrun_identity::Uuid::from_bytes([1; 16]),
    );
    let descriptor = |memory_base: Option<&str>| SealedArtifactDescriptor {
        artifact_id: "ck1".to_owned(),
        tenant_id: "acme".to_owned(),
        compatibility_fingerprint: "sha256:c0".to_owned(),
        cpu_template: "intel-v1".to_owned(),
        restore_format: RestoreFormat {
            family: "fc".to_owned(),
            revision: 3,
            ..RestoreFormat::default()
        },
        agent_wire: "2.0".to_owned(),
        memory_base: memory_base.map(str::to_owned),
        boot_fingerprint: "sha256:b0".to_owned(),
        origin: origin.clone(),
        operation_id: agentrun_identity::Uuid::from_bytes([9; 16]),
    };
    for memory_base in [None, Some("ck0")] {
        let sealed = descriptor(memory_base);
        // The descriptor also names the artifact and its tenant, and leaves out a base that is not
        // there, where a seal says that there is none.
        let mut said = serde_json::to_value(&sealed).unwrap();
        let said = said.as_object_mut().unwrap();
        assert!(said.remove("artifact_id").is_some() && said.remove("tenant_id").is_some());
        said.entry("memory_base").or_insert(serde_json::Value::Null);
        let asked = serde_json::to_value(seal_request(&sealed)).unwrap();
        assert_eq!(asked.as_object().unwrap(), said);
    }
}
