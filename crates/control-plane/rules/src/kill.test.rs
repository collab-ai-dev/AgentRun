use super::*;
use crate::testkit::{active as active_anchor, archived, deleted, node, uuid};

fn ended(owner: &NodeInstanceKey, tenancy: u64, archive_in_flight: bool) -> Ended {
    Ended {
        owner: owner.clone(),
        tenancy,
        archive_in_flight,
    }
}

#[test]
fn a_run_that_never_had_an_anchor_costs_the_store_nothing() {
    let here = node("here", 1);
    assert_eq!(ended(&here, 0, false).anchor_to_expect(), None);
    assert_eq!(ended(&here, 0, true).anchor_to_expect(), Some(absent()));
    for in_flight in [false, true] {
        assert_eq!(
            ended(&here, 3, in_flight).anchor_to_expect(),
            Some(active(&here, "3"))
        );
    }
}

#[test]
fn a_tombstone_needs_a_proof_that_nothing_runs() {
    let (here, there) = (node("here", 1), node("there", 2));
    let (mine, other, attempt) = (uuid(10), uuid(11), uuid(12));
    let run = ended(&here, 1, false);
    let pending = |owner: &NodeInstanceKey| {
        KillStep::Fence(Assignment {
            owner: owner.clone(),
            tenancy: "1".to_owned(),
            operation_id: attempt,
            lease_until: 900,
        })
    };
    let archive = |tenancy: &str| {
        KillStep::Bury(AnchorExpectation::ArchivedAnchorExpectation(
            ArchivedAnchorExpectation {
                kind: archived_anchor_expectation::Kind::Archived,
                artifact_id: "art".to_owned(),
                tenancy: tenancy.to_owned(),
            },
        ))
    };
    let end = |owner: &NodeInstanceKey, tenancy: &str| KillStep::End {
        owner: owner.clone(),
        expect: active(owner, tenancy),
    };
    let SandboxAnchor::DeletedAnchor(tombstone) = deleted(1, Some(mine)) else {
        panic!()
    };
    for (known, anchor, want) in [
        // Nothing is known yet.
        (None, None, KillStep::CancelCreate),
        (None, Some(active_anchor(&here, 1, None)), end(&here, "1")),
        (
            None,
            Some(active_anchor(&here, 1, Some(attempt))),
            pending(&here),
        ),
        (None, Some(archived(1, None)), archive("1")),
        (None, Some(deleted(1, Some(other))), KillStep::Gone),
        (None, Some(deleted(1, None)), KillStep::Gone),
        (
            None,
            Some(deleted(1, Some(mine))),
            KillStep::Replay(Box::new(tombstone.clone())),
        ),
        // The run ended here.
        (Some(&run), None, KillStep::Bury(absent())),
        (
            Some(&run),
            Some(active_anchor(&here, 1, None)),
            KillStep::Bury(active(&here, "1")),
        ),
        // The sandbox has moved on since, or runs again at this node: that run is another one.
        (
            Some(&run),
            Some(active_anchor(&here, 2, None)),
            end(&here, "2"),
        ),
        (
            Some(&run),
            Some(active_anchor(&there, 2, None)),
            end(&there, "2"),
        ),
        (
            Some(&run),
            Some(active_anchor(&there, 1, Some(attempt))),
            pending(&there),
        ),
        // Its own restore, which nobody confirmed: the attempt is what the tombstone names.
        (
            Some(&run),
            Some(active_anchor(&here, 1, Some(attempt))),
            pending(&here),
        ),
        (Some(&run), Some(archived(1, None)), archive("1")),
        (Some(&run), Some(deleted(1, Some(other))), KillStep::Gone),
    ] {
        assert_eq!(
            on_anchor(mine, known, anchor.as_ref()),
            want,
            "{known:?} {anchor:?}"
        );
    }
}

#[test]
fn a_fence_that_found_a_run_sends_the_kill_there() {
    use NodeRestoreFenceOutcome as Outcome;
    for (outcome, want) in [
        (Outcome::Running, FenceStep::End),
        (Outcome::Restoring, FenceStep::End),
        (Outcome::Failed, FenceStep::Bury),
        (Outcome::Fenced, FenceStep::Bury),
    ] {
        assert_eq!(on_fence(outcome), want);
    }
}
