use agentrun_internal_api::models::{
    ArtifactManifest, NodePublicationFailure, NodePublicationPhase, NodePublicationStatus,
    ObjectCopyRef,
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
