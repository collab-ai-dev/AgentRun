#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::Tenancy;

use super::{CapturedEnvd, still_up};
use crate::envd::{EnvdPhase, EnvdRun};
use crate::testing::{FakeNode, mutation, sandbox};

#[test]
fn only_a_ready_daemon_that_lacks_nothing_is_complete() {
    let captured = |phase, execution, variables_owed| CapturedEnvd {
        phase,
        execution,
        variables_owed,
    };
    let ready = EnvdPhase::Ready;
    assert_eq!(captured(ready, Some(7), false).complete(), Some(7));
    assert_eq!(captured(ready, Some(7), true).complete(), None);
    assert_eq!(captured(ready, None, false).complete(), None);
    assert_eq!(captured(EnvdPhase::Closed, Some(7), false).complete(), None);
    assert_eq!(
        captured(EnvdPhase::Starting, Some(7), false).complete(),
        None
    );
}

#[test]
fn a_memory_of_another_tenancy_or_that_says_nothing_brings_its_daemon_up_again() {
    let node = FakeNode::new();
    let id = sandbox();
    let options = crate::StartOptions {
        start: Some(serde_json::json!({"envd": true})),
        ..crate::StartOptions::default()
    };
    let engine = node.engine();
    engine
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    let request = crate::SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    let artifact = engine.snapshot(id, request).unwrap().artifact_id;
    let held = engine.checkpoint_record(&artifact).unwrap();
    let row = engine.core.row(&id).unwrap();
    let mut record = row.record.clone();
    let run = EnvdRun::of(&record).unwrap();
    let up = still_up(&record, &held).unwrap();
    assert_eq!((up.epoch, up.execution), (run.epoch + 1, run.execution));
    assert_eq!(up.credential, run.credential);

    let silent = crate::CheckpointRecord {
        envd: None,
        ..held.clone()
    };
    assert_eq!(still_up(&record, &silent), None);
    record.tenancy = Tenancy(record.tenancy.0 + 1);
    assert_eq!(still_up(&record, &held), None);
    record.envd = None;
    assert_eq!(still_up(&record, &held), None);
    assert_eq!(CapturedEnvd::of(&record), None);
}
