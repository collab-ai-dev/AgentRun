use std::collections::BTreeMap;

use agentrun_node_channel::remote::v1;
use serde_json::json;
use snafu::IntoError as _;

use super::*;
use crate::testkit::{Checkpoint, artifact, operation};

fn encode_json(order: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&order).unwrap()
}

#[test]
fn an_encode_order_round_trips_through_its_record() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let step = PublicationStep::Encode(Box::new(checkpoint.encode_order(Compression::Lz4)));
    let bytes = step.encode().unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.starts_with("{\"step\":\"encode\""), "{text}");
    assert!(text.contains("\"memory\":{\"encode\":{"), "{text}");
    assert!(text.contains("\"disk\":{\"local\":{"), "{text}");
    assert_eq!(PublicationStep::decode(&bytes).unwrap(), step);
    assert_eq!(step.kind(), StepKind::Encode);
    assert_eq!(step.artifact_id(), checkpoint.artifact);
}

#[test]
fn a_blob_plan_is_a_bare_word() {
    let a = artifact();
    let order = json!({
        "step": "encode",
        "artifact_id": a.to_string(),
        "operation_id": operation().to_string(),
        "memory": "blob",
        "disk": "blob",
        "written_drives": []
    });
    let PublicationStep::Encode(order) = PublicationStep::decode(&encode_json(order)).unwrap()
    else {
        panic!("not an encode");
    };
    assert_eq!(order.memory, Some(MemoryPlan::Blob));
    assert_eq!(order.disk, Some(DiskPlan::Blob));
    assert_eq!(order.class, StepClass::Background);
    assert!(order.artifact.is_none());
}

#[test]
fn an_unknown_plan_or_field_is_refused() {
    let a = artifact().to_string();
    let op = operation().to_string();
    for order in [
        json!({"step": "encode", "artifact_id": a, "operation_id": op, "written_drives": [], "disk": {"teleport": {}}}),
        json!({"step": "encode", "artifact_id": a, "operation_id": op, "written_drives": [], "colour": "red"}),
        // An order that does not say which drives hold writes is not one that says "none".
        json!({"step": "encode", "artifact_id": a, "operation_id": op, "disk": "blob"}),
        json!({"step": "publish", "artifact_id": a}),
        json!({"step": "send", "artifact_id": a, "manifest_digest": "sha256:00", "uploads": {}}),
    ] {
        let error = PublicationStep::decode(&encode_json(order.clone())).unwrap_err();
        assert_eq!(error.class(), FailureClass::Blocked, "{order}");
    }
}

#[test]
fn a_layout_that_names_a_file_twice_or_lacks_the_manifest_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let mut order = checkpoint.encode_order(Compression::None);
    if let Some(row) = &mut order.artifact {
        let first = row.layout[0].clone();
        row.layout.push(first);
    }
    assert!(order.check().is_err());
    let mut order = checkpoint.encode_order(Compression::None);
    if let Some(row) = &mut order.artifact {
        row.manifest_file = "missing.json".to_owned();
    }
    assert!(order.check().is_err());
}

#[test]
fn a_send_order_and_a_publish_request_decode() {
    let a = artifact();
    let digest = ContentDigest::of_bytes(b"manifest");
    let step = PublicationStep::Send(SendOrder {
        artifact_id: a,
        manifest_digest: digest,
        uploads: BTreeMap::from([("objects/x".to_owned(), "up-1".to_owned())]),
        peers_only: false,
        granted: Vec::new(),
        repair: Some(CopyRepair {
            location: "origin://o1/roots/sha256:00.c".to_owned(),
            copies: Vec::new(),
            stale: vec![ObjectName::Content(ObjectDigest::of_bytes(b"taken"))],
        }),
    });
    let request = v1::Publish {
        fence: 7,
        step: step.encode().unwrap(),
    };
    let (fence, decoded) = PublicationStep::from_request(&request).unwrap();
    assert_eq!(fence, 7);
    assert_eq!(decoded, step);
}

#[test]
fn outcomes_are_tagged_and_kept_with_their_fence() {
    let copy = SentCopy {
        name: ObjectName::Content(ObjectDigest::of_bytes(b"x")),
        copy: CopyId::new_v7(),
        size: 1,
        new: true,
    };
    let record = StepRecord {
        kind: StepKind::Send,
        fence: 3,
        outcome: PublicationOutcome::Sent {
            location: "origin://o1/roots/sha256:00.c".to_owned(),
            objects: vec![copy],
            sent_bytes: 1,
            present_bytes: 0,
        },
    };
    let bytes = record.encode().unwrap();
    let back: StepRecord = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(back, record);
    let answer = record.to_answer().unwrap();
    let text = String::from_utf8(answer.json).unwrap();
    assert!(text.starts_with("{\"outcome\":\"sent\""), "{text}");
    assert!(
        text.contains(&format!("\"name\":\"{}\"", copy.name)),
        "{text}"
    );

    let gone: PublicationOutcome = serde_json::from_str("{\"outcome\":\"gone\"}").unwrap();
    assert_eq!(gone, PublicationOutcome::Gone);
    let failed = PublicationOutcome::failed(
        &crate::error::StoppedSnafu.build(),
        BTreeMap::from([("k".to_owned(), "u".to_owned())]),
    );
    let text = serde_json::to_string(&failed).unwrap();
    assert!(text.contains("\"class\":\"retryable\""), "{text}");
    assert!(text.contains("\"open\":{\"k\":\"u\"}"), "{text}");
}

#[test]
fn a_failed_step_s_reason_names_what_caused_it() {
    let refused = agentrun_artifact_format::DiskChainDocument::decode(b"{}").unwrap_err();
    let cause = refused.to_string();
    let error = crate::error::FormatSnafu {
        what: "a disk chain document",
    }
    .into_error(refused);
    let PublicationOutcome::Failed { class, reason, .. } =
        PublicationOutcome::failed(&error, BTreeMap::new())
    else {
        panic!("a failed step answers its failure");
    };
    assert_eq!(class, FailureClass::Blocked);
    assert_eq!(
        reason,
        format!("a disk chain document breaks its portable format: {cause}")
    );
}
