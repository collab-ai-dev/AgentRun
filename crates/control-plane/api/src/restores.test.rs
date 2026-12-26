use agentrun_internal_api::models::{AnchorReplica, ArchivedAnchor, DeletedAnchor, PendingRestore};

use super::*;

#[test]
fn a_checkpoint_is_needed_while_the_anchor_names_it() {
    let named = |anchor: SandboxAnchor| names(&anchor, "a1");
    let of = |id: &str| id.to_owned();
    for (id, needed) in [("a1", true), ("a2", false)] {
        let archived = ArchivedAnchor {
            artifact_id: of(id),
            ..ArchivedAnchor::default()
        };
        assert_eq!(named(SandboxAnchor::ArchivedAnchor(archived)), needed);
        // The target it was given may still fail, and the next one reads it.
        let pending = ActiveAnchor {
            pending: Some(PendingRestore {
                artifact_id: of(id),
                ..PendingRestore::default()
            }),
            ..ActiveAnchor::default()
        };
        assert_eq!(named(SandboxAnchor::ActiveAnchor(pending)), needed);
        let replicated = ActiveAnchor {
            replica: Some(AnchorReplica {
                artifact_id: of(id),
                ..AnchorReplica::default()
            }),
            ..ActiveAnchor::default()
        };
        assert_eq!(named(SandboxAnchor::ActiveAnchor(replicated)), needed);
    }
    assert!(!named(SandboxAnchor::ActiveAnchor(ActiveAnchor::default())));
    assert!(!named(SandboxAnchor::DeletedAnchor(
        DeletedAnchor::default()
    )));
}
