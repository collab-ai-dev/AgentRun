#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_domain::Size;
use agentrun_node_store::NodeState;

use super::{ResumeRequest, resume_size};
use crate::testing::{FakeNode, mutation, sandbox};
use crate::{EngineError, PauseRequest, StartOptions};

fn pause_request() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

#[test]
fn a_resume_s_size_is_checked_against_its_boot_before_anything_is_written() {
    let node = FakeNode::new();
    let engine = node.engine();
    // A fixed boot runs exactly its size.
    let fixed = node.create();
    engine.pause(fixed, pause_request()).unwrap();
    let row = engine.get(fixed).unwrap();
    let size = row.size();
    assert_eq!(resume_size(row.entry(), None, None).unwrap(), None);
    assert_eq!(
        resume_size(row.entry(), Some(size.vcpus()), Some(size.mem_mib())).unwrap(),
        None,
        "the size it has does nothing"
    );
    assert!(matches!(
        resume_size(row.entry(), Some(size.vcpus() + 1), None),
        Err(EngineError::Conflict { .. })
    ));
    assert!(matches!(
        resume_size(row.entry(), None, Some(size.mem_mib() + 128)),
        Err(EngineError::Conflict { .. })
    ));
    let refused = engine.resume_with(
        fixed,
        ResumeRequest {
            vcpus: Some(size.vcpus() + 1),
            ..ResumeRequest::plain(mutation())
        },
    );
    assert!(matches!(refused, Err(EngineError::Conflict { .. })));
    assert_eq!(
        engine.get(fixed).unwrap().state(),
        NodeState::Paused,
        "a refused size writes nothing"
    );

    // A resizable boot of 1 vCPU and 2,048 MiB, up to 4 vCPUs and 4,096 MiB.
    let resizable = node.create_resizable();
    engine.pause(resizable, pause_request()).unwrap();
    let row = engine.get(resizable).unwrap();
    assert_eq!(
        resume_size(row.entry(), Some(3), Some(3_072)).unwrap(),
        Some(Size::new(3, 3_072).unwrap())
    );
    assert!(matches!(
        resume_size(row.entry(), Some(5), None),
        Err(EngineError::Conflict { .. })
    ));
    assert!(matches!(
        resume_size(row.entry(), None, Some(8_192)),
        Err(EngineError::Conflict { .. })
    ));
    assert!(matches!(
        resume_size(row.entry(), Some(0), None),
        Err(EngineError::Conflict { .. })
    ));
    // A grow of one and a shrink of the other is sent apart.
    assert!(matches!(
        resume_size(row.entry(), Some(2), Some(1_024)),
        Err(EngineError::InvalidRequest { .. })
    ));
    // A memory restore runs at its paused size: the caller resizes after.
    let resumed = engine
        .resume_with(
            resizable,
            ResumeRequest {
                vcpus: Some(3),
                mem_mib: Some(3_072),
                ..ResumeRequest::plain(mutation())
            },
        )
        .unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    assert_eq!(resumed.size(), Size::new(1, 2_048).unwrap());
}

#[test]
fn a_resume_that_restarts_the_application_waits_for_its_readiness() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = sandbox();
    engine
        .create_with_options(
            node.boot_request(id),
            StartOptions {
                environment: std::iter::once(("A".to_owned(), "1".to_owned())).collect(),
                ..StartOptions::default()
            },
        )
        .unwrap();
    engine.pause(id, pause_request()).unwrap();
    let resumed = engine
        .resume_with(
            id,
            ResumeRequest {
                restart_application: true,
                ..ResumeRequest::plain(mutation())
            },
        )
        .unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    assert_eq!(node.guest.script.lock().restarts.len(), 1);
    // A replacement that is not ready answers start_failed, and the guest runs on.
    engine.pause(id, pause_request()).unwrap();
    node.guest.script.lock().fail_readiness.push(id);
    let failed = engine.resume_with(
        id,
        ResumeRequest {
            restart_application: true,
            ..ResumeRequest::plain(mutation())
        },
    );
    assert!(
        matches!(failed, Err(EngineError::StartFailed { .. })),
        "{failed:?}"
    );
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
}
