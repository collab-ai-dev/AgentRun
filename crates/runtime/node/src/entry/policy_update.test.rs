#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_error::{ErrorExt, InternalCode, StatusCode};
use agentrun_identity::{OperationId, SandboxId};
use agentrun_net::AdmissionPhase;

use super::{PolicyUpdate, UpdateRecord, commit_section};
use crate::entry::admit::{section_of, standing};
use crate::entry::reads::BindingPhase;
use crate::error::EngineError;
use crate::kp::{Crash, Point, hook};
use crate::subsystems::PolicyStep;
use crate::testing::{FakeNode, mutation, networked, sandbox};
use crate::{Mutation, NetworkBinding};

const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000001";
const OTHER: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000002";
const THIRD: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000003";

fn node() -> (FakeNode, SandboxId) {
    let node = FakeNode::new();
    node.network.transfers.store(true, Ordering::Release);
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .unwrap();
    (node, id)
}

fn update(expected_revision: u64, digest: &str, mutation: Mutation) -> PolicyUpdate {
    PolicyUpdate {
        mutation,
        expected_revision,
        binding: NetworkBinding {
            policy_digest: digest.to_owned(),
            stated: None,
        },
        budget: Duration::from_secs(5),
    }
}

fn code(error: &EngineError) -> InternalCode {
    match error.status_code() {
        StatusCode::Internal(code) => code,
        StatusCode::Public(_) => panic!("a public code: {error}"),
    }
}

/// The admission recorded open and the marks the kernel's gates hold: exactly that one.
fn only_open(node: &FakeNode, id: SandboxId) -> crate::subsystems::EgressAdmission {
    let (phase, admission) = standing(&node.engine().core, &id).unwrap().unwrap();
    assert_eq!(phase, AdmissionPhase::Open);
    let gates: Vec<(u64, u32)> = node.network.gates.lock().iter().copied().collect();
    assert_eq!(gates, vec![(admission.epoch, admission.mark)]);
    admission
}

#[test]
fn an_update_transfers_the_run_to_another_mark_under_the_new_digest() {
    let (node, id) = node();
    let before = only_open(&node, id);
    let asked = mutation();
    let view = node
        .engine()
        .update_network_policy(id, update(1, OTHER, asked))
        .unwrap();
    assert_eq!(view.phase, BindingPhase::Applied);
    assert_eq!(view.desired_revision, 2);
    assert_eq!(view.active_revision, Some(2));
    assert_eq!(view.last_applied_revision, 2);
    assert_eq!(view.active_digest.as_deref(), Some(OTHER));
    assert_eq!(view.operation_id, Some(asked.operation_id));
    assert_eq!(
        *node.network.steps.lock(),
        vec![
            PolicyStep::Stage,
            PolicyStep::Prepare,
            PolicyStep::Commit,
            PolicyStep::Publish,
        ]
    );
    let after = only_open(&node, id);
    assert_ne!(after.mark, before.mark, "the replacement has its own mark");
    assert_eq!(after.policy_digest, OTHER);
    assert_eq!(after.admission, before.admission + 1);
    assert_eq!(after.generation, before.generation);
    // The read answers what the update answered.
    let read = node.engine().network_binding(id).unwrap();
    assert_eq!(read.recorded_revision, 2);
    assert_eq!(read.active_digest.as_deref(), Some(OTHER));
    // A repeat answers the recorded outcome and changes nothing.
    let again = node
        .engine()
        .update_network_policy(id, update(1, OTHER, asked))
        .unwrap();
    assert_eq!(again, view);
    assert_eq!(node.network.steps.lock().len(), 4);
    // The same operation with another request is refused.
    let changed = Mutation {
        digest: agentrun_identity::SemanticDigest::of_bytes(b"another"),
        ..asked
    };
    let error = node
        .engine()
        .update_network_policy(id, update(1, THIRD, changed))
        .unwrap_err();
    assert!(
        matches!(error, EngineError::IdempotencyConflict { .. }),
        "{error}"
    );
    // A resume after a pause reopens under the new digest.
    node.engine()
        .pause(
            id,
            crate::PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
        )
        .unwrap();
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(only_open(&node, id).policy_digest, OTHER);
    assert_eq!(
        node.engine().network_binding(id).unwrap().recorded_revision,
        2
    );
}

#[test]
fn a_stale_revision_a_stopped_run_and_a_node_without_transfers_are_refused() {
    let (node, id) = node();
    let error = node
        .engine()
        .update_network_policy(id, update(7, OTHER, mutation()))
        .unwrap_err();
    assert_eq!(code(&error), InternalCode::Conflict, "{error}");
    assert!(node.network.steps.lock().is_empty());
    node.network.transfers.store(false, Ordering::Release);
    let error = node
        .engine()
        .update_network_policy(id, update(1, OTHER, mutation()))
        .unwrap_err();
    assert_eq!(code(&error), InternalCode::Unsupported, "{error}");
    node.network.transfers.store(true, Ordering::Release);
    // A run with no network has no binding to update.
    let bare = node.create();
    let error = node
        .engine()
        .update_network_policy(bare, update(1, OTHER, mutation()))
        .unwrap_err();
    assert_eq!(code(&error), InternalCode::Unsupported, "{error}");
    node.engine().kill(id, mutation()).unwrap();
    assert!(
        node.engine()
            .update_network_policy(id, update(1, OTHER, mutation()))
            .is_err()
    );
    assert!(node.network.steps.lock().is_empty());
}

/// Each update takes the marks that the one before it left, also across a restart: a mark that was
/// kept would let a flow out under a policy that no longer stands.
#[test]
fn updates_in_a_row_leave_one_mark_open_also_across_a_restart() {
    let (mut node, id) = node();
    let mut seen = vec![only_open(&node, id)];
    for (at, digest) in [OTHER, THIRD, DIGEST, OTHER, THIRD].into_iter().enumerate() {
        // Before the third: the node starts again between two updates.
        if at == 2 {
            node.restart();
            node.network.transfers.store(true, Ordering::Release);
        }
        let revision = u64::try_from(at).unwrap() + 1;
        let view = node
            .engine()
            .update_network_policy(id, update(revision, digest, mutation()))
            .unwrap();
        assert_eq!(view.phase, BindingPhase::Applied, "update {at}");
        assert_eq!(view.active_revision, Some(revision + 1), "update {at}");
        let open = only_open(&node, id);
        let last = seen.last().unwrap();
        assert_eq!(open.policy_digest, digest);
        assert_ne!(open.mark, last.mark, "update {at}");
        assert_eq!(open.admission, last.admission + 1, "update {at}");
        seen.push(open);
    }
}

#[test]
fn an_update_to_the_digest_that_stands_moves_the_revision_alone() {
    let (node, id) = node();
    let before = only_open(&node, id);
    let view = node
        .engine()
        .update_network_policy(id, update(1, DIGEST, mutation()))
        .unwrap();
    assert_eq!(view.recorded_revision, 2);
    assert!(node.network.steps.lock().is_empty());
    assert_eq!(only_open(&node, id), before);
}

#[test]
fn a_preparation_the_worker_refuses_abandons_the_update_and_the_binding_stands() {
    let (node, id) = node();
    let before = only_open(&node, id);
    node.network.fail_steps.lock().push(PolicyStep::Prepare);
    let asked = mutation();
    let error = node
        .engine()
        .update_network_policy(id, update(1, OTHER, asked))
        .unwrap_err();
    assert_eq!(code(&error), InternalCode::NetworkUnavailable, "{error}");
    assert!(error.is_retryable());
    assert!(node.network.steps.lock().contains(&PolicyStep::Abandon));
    assert!(!node.network.steps.lock().contains(&PolicyStep::Commit));
    assert_eq!(only_open(&node, id), before);
    let view = node.engine().network_binding(id).unwrap();
    assert_eq!(view.phase, BindingPhase::Applied);
    assert_eq!(view.recorded_revision, 1);
    assert_eq!(view.active_digest.as_deref(), Some(DIGEST));
    assert!(view.failure.is_some());
    // The repeat answers the recorded failure.
    let again = node
        .engine()
        .update_network_policy(id, update(1, OTHER, asked))
        .unwrap_err();
    assert_eq!(code(&again), InternalCode::NetworkUnavailable);
    // Another operation applies once the worker prepares.
    node.network.fail_steps.lock().clear();
    let view = node
        .engine()
        .update_network_policy(id, update(1, OTHER, mutation()))
        .unwrap();
    assert_eq!(view.recorded_revision, 2);
    assert_eq!(only_open(&node, id).policy_digest, OTHER);
}

#[test]
fn a_lost_commit_answer_is_read_back_from_the_evidence() {
    let (node, id) = node();
    node.network.lost.store(true, Ordering::Release);
    let view = node
        .engine()
        .update_network_policy(id, update(1, OTHER, mutation()))
        .unwrap();
    assert_eq!(view.phase, BindingPhase::Applied);
    assert_eq!(only_open(&node, id).policy_digest, OTHER);
    assert!(!node.network.steps.lock().contains(&PolicyStep::Abandon));
}

#[test]
fn a_refused_commit_whose_evidence_shows_the_stage_abandons() {
    let (node, id) = node();
    let before = only_open(&node, id);
    node.network.fail_steps.lock().push(PolicyStep::Commit);
    let error = node
        .engine()
        .update_network_policy(id, update(1, OTHER, mutation()))
        .unwrap_err();
    assert_eq!(code(&error), InternalCode::NetworkUnavailable, "{error}");
    assert_eq!(only_open(&node, id), before);
    assert_eq!(
        node.engine().network_binding(id).unwrap().recorded_revision,
        1
    );
}

#[test]
fn a_failed_publication_closes_both_marks_and_a_later_update_repairs() {
    let (node, id) = node();
    node.network.fail_steps.lock().push(PolicyStep::Publish);
    let error = node
        .engine()
        .update_network_policy(id, update(1, OTHER, mutation()))
        .unwrap_err();
    assert_eq!(code(&error), InternalCode::NetworkUnavailable, "{error}");
    assert!(node.network.gates.lock().is_empty(), "both marks are cut");
    let view = node.engine().network_binding(id).unwrap();
    assert_eq!(view.phase, BindingPhase::Closed);
    assert_eq!(view.active_revision, None);
    assert_eq!(view.recorded_revision, 1);
    let (phase, _) = standing(&node.engine().core, &id).unwrap().unwrap();
    assert_eq!(phase, AdmissionPhase::Retired);
    // The repair opens a fresh admission under the new digest.
    node.network.fail_steps.lock().clear();
    let view = node
        .engine()
        .update_network_policy(id, update(1, THIRD, mutation()))
        .unwrap();
    assert_eq!(view.phase, BindingPhase::Applied);
    assert_eq!(view.recorded_revision, 2);
    assert_eq!(only_open(&node, id).policy_digest, THIRD);
}

#[test]
fn an_unreadable_commit_closes_and_a_refused_close_stays_closing_until_it_succeeds() {
    let (node, id) = node();
    node.network
        .fail_steps
        .lock()
        .extend([PolicyStep::Commit, PolicyStep::Close]);
    node.network.unreadable.store(true, Ordering::Release);
    let error = node
        .engine()
        .update_network_policy(id, update(1, OTHER, mutation()))
        .unwrap_err();
    assert_eq!(code(&error), InternalCode::NetworkUnavailable, "{error}");
    assert_eq!(
        node.engine().network_binding(id).unwrap().phase,
        BindingPhase::Closing
    );
    // While the close is refused, every update is refused.
    let error = node
        .engine()
        .update_network_policy(id, update(1, THIRD, mutation()))
        .unwrap_err();
    assert_eq!(code(&error), InternalCode::NetworkUnavailable, "{error}");
    // Once the close succeeds, the update repairs the binding.
    node.network.fail_steps.lock().clear();
    node.network.unreadable.store(false, Ordering::Release);
    let view = node
        .engine()
        .update_network_policy(id, update(1, THIRD, mutation()))
        .unwrap();
    assert_eq!(view.phase, BindingPhase::Applied);
    assert_eq!(only_open(&node, id).policy_digest, THIRD);
}

#[test]
fn a_preparation_that_leaves_no_time_for_the_publication_is_given_up_before_the_commit() {
    let (node, id) = node();
    *node.network.prepares_for.lock() = Duration::from_millis(350);
    let short = PolicyUpdate {
        budget: Duration::from_millis(400),
        ..update(1, OTHER, mutation())
    };
    let error = node.engine().update_network_policy(id, short).unwrap_err();
    assert!(error.to_string().contains("too little time"), "{error}");
    assert!(!node.network.steps.lock().contains(&PolicyStep::Commit));
    assert_eq!(only_open(&node, id).policy_digest, DIGEST);
    let view = node.engine().network_binding(id).unwrap();
    assert_eq!(view.phase, BindingPhase::Applied);
    // With time left it applies.
    node.engine()
        .update_network_policy(id, update(1, OTHER, mutation()))
        .unwrap();
    assert_eq!(only_open(&node, id).policy_digest, OTHER);
}

/// Every kill point and commit point an update reaches, in order.
fn points_of(command: impl FnOnce()) -> Vec<Point> {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let record = std::rc::Rc::clone(&seen);
    hook::arm(move |point, _| {
        record.borrow_mut().push(point);
        false
    });
    command();
    hook::disarm();
    seen.take()
}

#[test]
fn a_crash_at_every_point_of_an_update_settles_by_the_kernel_evidence() {
    let points = {
        let (node, id) = node();
        points_of(|| {
            node.engine()
                .update_network_policy(id, update(1, OTHER, mutation()))
                .unwrap();
        })
    };
    for label in ["NP1", "NP2", "NP3"] {
        assert!(points.contains(&Point::Named(label)), "{points:?}");
    }
    for index in 0..points.len() {
        let label = format!("crashed at point {index} ({:?})", points[index]);
        let (mut node, id) = node();
        let asked = mutation();
        let mut seen = 0;
        hook::arm(move |_, _| {
            seen += 1;
            seen == index + 1
        });
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            node.engine()
                .update_network_policy(id, update(1, OTHER, asked))
        }));
        hook::disarm();
        let payload = outcome.expect_err(&label);
        assert!(payload.downcast_ref::<Crash>().is_some(), "{label}");
        node.restart();
        node.engine().run_chores();
        // Exactly one admission is recorded open, and the gates hold its mark alone.
        let open = only_open(&node, id);
        let committed = points[..=index].contains(&Point::Named("NP2"));
        // A commit whose end nobody saw is no applied update before its worker serves it.
        let view = node.engine().network_binding(id).unwrap();
        if view.phase == BindingPhase::Transferring {
            assert!(committed, "{label}");
            assert_eq!(view.active_digest.as_deref(), Some(OTHER), "{label}");
            assert_eq!((view.desired_revision, view.last_applied_revision), (2, 1));
            assert_eq!(node.engine().mend_networks(), 1, "{label}");
        } else {
            assert_ne!(points[index], Point::Named("NP2"));
            assert_eq!(node.engine().mend_networks(), 0, "{label}");
        }
        let view = node.engine().network_binding(id).unwrap();
        assert_eq!(view.phase, BindingPhase::Applied, "{label}");
        if committed {
            assert_eq!(open.policy_digest, OTHER, "{label}: a proven commit wins");
            assert_eq!(view.recorded_revision, 2, "{label}");
        } else {
            assert_eq!(
                open.policy_digest, DIGEST,
                "{label}: the replacement never opens"
            );
            assert_eq!(view.recorded_revision, 1, "{label}");
        }
        assert_eq!(
            view.active_digest.as_deref(),
            Some(open.policy_digest.as_str())
        );
        // The repeat answers what recovery recorded, never in flight.
        let again = node
            .engine()
            .update_network_policy(id, update(1, OTHER, asked));
        if let Err(error) = &again {
            assert_eq!(
                code(error),
                InternalCode::NetworkUnavailable,
                "{label}: {error}"
            );
        }
        // Another update applies from where the binding stands (a crash before the journal
        // left nothing, and the repeat applied).
        let view = node.engine().network_binding(id).unwrap();
        let view = node
            .engine()
            .update_network_policy(id, update(view.recorded_revision, THIRD, mutation()))
            .unwrap();
        assert_eq!(view.active_digest.as_deref(), Some(THIRD), "{label}");
        assert_eq!(only_open(&node, id).policy_digest, THIRD, "{label}");
    }
}

fn stated(name: &str) -> Option<crate::StatedNetwork> {
    Some(crate::StatedNetwork(serde_json::json!({ "network": name })))
}

fn stating(expected_revision: u64, digest: &str, name: &str) -> PolicyUpdate {
    let mut update = update(expected_revision, digest, mutation());
    update.binding.stated = stated(name);
    update
}

fn row(node: &FakeNode, id: SandboxId) -> crate::RowNetwork {
    crate::row_network(node.engine().get(id).unwrap().entry()).unwrap()
}

#[test]
fn an_update_s_statement_is_the_row_s_once_it_applies() {
    let (node, id) = node();
    assert_eq!(row(&node, id).stated, None, "the create stated nothing");
    // A transfer to another digest.
    node.engine()
        .update_network_policy(id, stating(1, OTHER, "other"))
        .unwrap();
    let after = row(&node, id);
    assert_eq!(after.policy_digest, OTHER);
    assert_eq!(after.revision, 2);
    assert_eq!(after.stated, stated("other"));
    // The digest that stands under another statement: the revision and the statement move.
    node.engine()
        .update_network_policy(id, stating(2, OTHER, "restated"))
        .unwrap();
    let after = row(&node, id);
    assert_eq!(after.revision, 3);
    assert_eq!(after.stated, stated("restated"));
}

#[test]
fn an_update_that_does_not_apply_leaves_the_statement_that_stood() {
    let (node, id) = node();
    node.engine()
        .update_network_policy(id, stating(1, OTHER, "other"))
        .unwrap();
    node.network.fail_steps.lock().push(PolicyStep::Prepare);
    node.engine()
        .update_network_policy(id, stating(2, THIRD, "third"))
        .unwrap_err();
    let after = row(&node, id);
    assert_eq!(after.policy_digest, OTHER);
    assert_eq!(after.revision, 2);
    assert_eq!(after.stated, stated("other"));
}

#[test]
fn the_bindings_that_stand_across_a_restart_are_the_running_ones_with_no_update_under_way() {
    let node = FakeNode::new();
    let (runs, paused, updating) = (sandbox(), sandbox(), sandbox());
    for id in [runs, paused, updating] {
        node.engine()
            .create_with_options(node.boot_request(id), networked(DIGEST))
            .unwrap();
    }
    node.create();
    let pause = crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    node.engine().pause(paused, pause).unwrap();
    let core = &node.engine().core;
    let update = |phase| {
        let entry = core.row(&updating).unwrap();
        let mut section = section_of(&entry).unwrap();
        let operation_id = OperationId::new_create();
        section.update = Some(UpdateRecord {
            operation_id,
            desired_revision: 2,
            digest: "sha256:cc".to_owned(),
            phase,
            failure: None,
            stated: None,
        });
        commit_section(core, &operation_id, &entry, &section, &[]).unwrap();
    };
    let standing = || {
        let mut found: Vec<_> = crate::standing_bindings(&core.store)
            .into_iter()
            .map(|binding| (binding.sandbox, binding.generation, binding.policy_digest))
            .collect();
        found.sort_by_key(|(sandbox, ..)| sandbox.to_string());
        found
    };
    let of = |id| {
        let generation = core.row(&id).unwrap().record.execution_generation.0;
        (id, generation, DIGEST.to_owned())
    };
    update(BindingPhase::Transferring);
    assert_eq!(standing(), [of(runs)]);
    update(BindingPhase::Applied);
    let mut both = [of(runs), of(updating)];
    both.sort_by_key(|(sandbox, ..)| sandbox.to_string());
    assert_eq!(standing(), both);
}

#[test]
fn an_update_keeps_the_runs_slot_in_the_admission_that_replaces_the_one_that_stood() {
    let (node, id) = node();
    node.network
        .lends_slots
        .store(true, std::sync::atomic::Ordering::SeqCst);
    node.engine()
        .update_network_policy(id, update(1, OTHER, mutation()))
        .unwrap();
    let standing = crate::standing_slots(&node.engine().core.store);
    let generation = node.engine().get(id).unwrap().generation().0;
    assert_eq!(standing.len(), 1);
    assert_eq!(standing[0].slot, crate::testing::fake_slot(generation));
}
