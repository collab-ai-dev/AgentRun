#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::time::Duration;

use agentrun_node::{CutDisk, LayerPlan, PublishTools};

use super::DaemonPublishTools;
use crate::children::EncodePlan;
use crate::toolkit_builds::ChildCommand;

fn plan() -> LayerPlan {
    LayerPlan {
        disk: CutDisk {
            dir: PathBuf::from("/srv/d0/deltas/pins/publish-x"),
            head: Some("cut-x.d0.cow".to_owned()),
            base: PathBuf::from("/srv/d0/deltas/pins/publish-x/drive-0.base"),
        },
        lower: PathBuf::from("/srv/d0/decoded/metadata.img"),
        devices: vec![PathBuf::from("/srv/d0/decoded/base.img")],
        max_entries: None,
    }
}

#[test]
fn the_engines_plan_is_what_the_child_reads() {
    let text = serde_json::to_vec(&plan()).unwrap();
    let read: EncodePlan = serde_json::from_slice(&text).unwrap();
    assert_eq!(read.disk.head.as_deref(), Some("cut-x.d0.cow"));
    assert_eq!((read.lower, read.devices), (plan().lower, plan().devices));
    assert_eq!(read.max_entries, None);
}

#[test]
fn a_child_that_fails_fails_the_encode_and_a_node_with_no_remote_stores_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let tools = DaemonPublishTools {
        child: ChildCommand {
            program: PathBuf::from("/usr/bin/false"),
            confinement: crate::command::Confinement {
                held: None,
                heap_mib: 512,
            },
        },
        remote: None,
    };
    let error = tools
        .encode_layer(
            &plan(),
            &dir.path().join("layer.tar"),
            &dir.path().join("direct.tar"),
            std::time::Instant::now() + Duration::from_secs(30),
        )
        .unwrap_err();
    assert!(error.to_string().contains("failed"), "{error}");
    assert!(
        !dir.path().join("layer.plan.json").exists(),
        "the plan is removed"
    );
    let error = tools
        .store(
            "objects/x.y",
            dir.path(),
            0,
            "sha256:00",
            Duration::from_secs(1),
        )
        .unwrap_err();
    assert!(error.to_string().contains("no remote process"), "{error}");
}
