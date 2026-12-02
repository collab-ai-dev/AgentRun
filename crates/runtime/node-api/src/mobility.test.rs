#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_internal_api::models as internal;
use serde_json::json;

use super::{handoff_plan, handoff_record};

fn plan(mode: serde_json::Value) -> internal::HandoffPlan {
    serde_json::from_value(json!({
        "migration_id": "0190f000aaaa7bbb8ccc000000000042",
        "target": {"node_id": "node-b", "instance_uid": "0190f000aaaa7bbb8ccc000000000002"},
        "restore_operation_id": "0190f000aaaa7bbb8ccc000000000043",
        "mode": mode,
        "restore_lease_secs": 120,
        "retry_attempts": 3,
        "retry_window_secs": 600,
        "restore_plan": {
            "operation_digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
            "remote_memory": [],
            "rootfs": [],
            "network_authority": {"mandatory_epoch": 0},
            "archive_target": "object_storage"
        }
    }))
    .unwrap()
}

#[test]
fn a_plan_is_kept_unchanged_and_read_for_its_mode() {
    let running = plan(json!({"kind": "running", "stop_timeout_secs": 30}));
    let record = handoff_record(&running).unwrap();
    assert!(record.running);
    assert_eq!(record.stop_timeout_secs, 30);
    assert_eq!(record.migration, running.migration_id);
    assert_eq!(handoff_plan(&record).unwrap(), running, "carried unchanged");
    let paused = handoff_record(&plan(json!({"kind": "paused"}))).unwrap();
    assert!(!paused.running);
    assert_eq!(paused.stop_timeout_secs, 0);
}
