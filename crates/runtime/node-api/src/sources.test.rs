#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_error::{ErrorExt as _, InternalCode};
use agentrun_identity::Uuid;
use agentrun_internal_api::models as internal;

use super::{ForkSources, TAKEN_AT_ONCE};
use crate::error::NodeApiError;

#[test]
fn a_source_is_taken_once_and_forgotten_however_its_capture_ends() {
    let sources = ForkSources::new();
    let operation = Uuid::now_v7();
    assert_eq!(sources.disposition(operation), None);
    let taken = sources.take(operation).unwrap().unwrap();
    assert!(sources.take(operation).unwrap().is_none());
    let open = sources.disposition(operation).unwrap();
    assert_eq!(open.disposition, internal::Disposition::Indeterminate);
    assert_eq!(open.phase, internal::NodeOperationPhase::Prepared);
    drop(taken);
    assert_eq!(sources.disposition(operation), None, "the journal says it");

    // A capture that panics leaves nothing behind either.
    let taken = sources.take(operation).unwrap().unwrap();
    let ended = std::thread::spawn(move || {
        let _taken = taken;
        std::panic::resume_unwind(Box::new("the capture"));
    });
    assert!(ended.join().is_err());
    let taken = sources.take(operation).unwrap().unwrap();

    // One that was refused for good says why, and is not taken again.
    taken.refuse(&NodeApiError::refused(
        InternalCode::Conflict,
        "the hook failed",
    ));
    let refused = sources.disposition(operation).unwrap();
    assert_eq!(refused.disposition, internal::Disposition::NotApplied);
    assert_eq!(refused.phase, internal::NodeOperationPhase::Failed);
    assert!(refused.error.unwrap().message.contains("the hook failed"));
    assert!(sources.take(operation).unwrap().is_none());
}

#[test]
fn a_node_takes_so_many_sources_and_refuses_the_next_for_now() {
    let sources = ForkSources::new();
    let mut held: Vec<_> = (0..TAKEN_AT_ONCE)
        .map(|_| sources.take(Uuid::now_v7()).unwrap().unwrap())
        .collect();
    let refused = sources.take(Uuid::now_v7()).unwrap_err();
    assert!(refused.is_retryable(), "{refused}");
    // A refused source holds no place.
    let one = held.pop().unwrap();
    one.refuse(&NodeApiError::refused(
        InternalCode::Conflict,
        "the hook failed",
    ));
    assert!(sources.take(Uuid::now_v7()).unwrap().is_some());
}
