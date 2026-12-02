#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use agentrun_node_store::{ExpiryAction, NodeState};

use super::PatchRequest;
use crate::testing::{FakeNode, mutation};
use crate::{EngineError, LifecyclePolicy, PauseRequest};

fn labels(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

fn lifecycle(ttl_secs: u64) -> LifecyclePolicy {
    LifecyclePolicy {
        ttl_secs: Some(ttl_secs),
        on_expiry: ExpiryAction::Pause,
        expiry_pause_kind: Some("memory".to_owned()),
        auto_resume: false,
        idle_timeout_secs: Some(0),
    }
}

#[test]
fn a_patch_replaces_labels_and_lifecycle_and_restarts_nothing() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    let before = engine.get(id).unwrap();
    node.clock.advance(1_000);
    let patch = PatchRequest {
        mutation: mutation(),
        labels: Some(labels(&[("team", "a")])),
        lifecycle: Some(lifecycle(600)),
    };
    let patched = engine.patch(id, patch.clone()).unwrap();
    let record = &patched.entry().record;
    assert_eq!(record.labels, labels(&[("team", "a")]));
    assert_eq!(record.lifecycle.ttl_secs, Some(600));
    assert_eq!(record.lifecycle.on_expiry, ExpiryAction::Pause);
    assert!(!record.lifecycle.auto_resume);
    assert_eq!(
        patched.deadline_ms(),
        before.deadline_ms(),
        "a lifecycle patch moves no deadline"
    );
    assert_eq!(patched.execution_id(), before.execution_id());
    // An exact replay answers the row; another body under the key is a conflict.
    let replayed = engine.patch(id, patch.clone()).unwrap();
    assert_eq!(replayed.entry().record.labels, labels(&[("team", "a")]));
    let mut other = patch.clone();
    other.mutation.digest = agentrun_identity::SemanticDigest::of_bytes(b"other");
    assert!(matches!(
        engine.patch(id, other),
        Err(EngineError::IdempotencyConflict { .. })
    ));
    // A patch that names labels alone keeps the lifecycle.
    let relabeled = engine
        .patch(
            id,
            PatchRequest {
                mutation: mutation(),
                labels: Some(BTreeMap::new()),
                lifecycle: None,
            },
        )
        .unwrap();
    assert!(relabeled.entry().record.labels.is_empty());
    assert_eq!(relabeled.entry().record.lifecycle.ttl_secs, Some(600));
    // The next touch runs under the patched TTL.
    node.clock.advance(1_000);
    let touched = engine.touch(id, mutation()).unwrap();
    assert_eq!(
        touched.deadline_ms(),
        crate::Clock::now_ms(&node.clock) + 600_000
    );
}

#[test]
fn a_paused_sandbox_is_patched_and_a_moving_one_is_refused() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    engine
        .pause(
            id,
            PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
        )
        .unwrap();
    let patched = engine
        .patch(
            id,
            PatchRequest {
                mutation: mutation(),
                labels: Some(labels(&[("k", "v")])),
                lifecycle: None,
            },
        )
        .unwrap();
    assert_eq!(patched.state(), NodeState::Paused);
    assert_eq!(patched.entry().record.labels, labels(&[("k", "v")]));
    // Too many labels are refused before anything is written.
    let many: BTreeMap<String, String> = (0..129).map(|i| (format!("k{i}"), "v".into())).collect();
    assert!(matches!(
        engine.patch(
            id,
            PatchRequest {
                mutation: mutation(),
                labels: Some(many),
                lifecycle: None,
            },
        ),
        Err(EngineError::InvalidRequest { .. })
    ));
    engine.kill(id, mutation()).unwrap();
    assert!(
        engine
            .patch(
                id,
                PatchRequest {
                    mutation: mutation(),
                    labels: None,
                    lifecycle: None,
                },
            )
            .is_err(),
        "an ended row takes no patch"
    );
}
