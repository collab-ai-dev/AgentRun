//! The collection model: condemn, deliver, decide, delete and republish, with delayed collectors,
//! against the store's own collection logic, model nodes and a real directory origin. No
//! round may ever delete a copy that a live record names or that a node claimed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_cp_collector::{AdmittedNode, ControlStore, Mode, RoundOutcome};
use agentrun_internal_api::models::{CondemnationMode, CondemnationState, NodeInstanceKey};
use agentrun_origin::{CopyKey, DeleteOutcome};
use support::*;

const MINUTE: Duration = Duration::from_secs(60);

#[tokio::test]
async fn an_unreached_old_copy_is_condemned_delivered_decided_and_deleted() {
    let cell = Cell::new();
    let a = cell.add_node("node-a");
    let b = cell.add_node("node-b");
    let orphan = cell.upload(name(1), DAY * 2).await;
    let (_, live) = cell.publish(name(2), DAY * 2).await;
    let (released, gone) = cell.publish(name(3), DAY * 2).await;
    cell.store.release(released);
    let young = cell.upload(name(4), MINUTE).await;

    let collector = cell.collector("c1", settings(Mode::Enforce));
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 2 });
    assert_eq!(report.fence, Some(1));
    assert_eq!((report.candidates, report.doomed), (2, 2));
    assert!(!cell.exists(&orphan));
    assert!(!cell.exists(&gone));
    assert!(cell.exists(&live), "a live record's copy stays");
    assert!(
        cell.exists(&young),
        "a copy younger than the minimum age stays"
    );
    assert_eq!(cell.store.copy_state(&gone), Some(CopyState::Deleted));
    assert_eq!(cell.store.copy_state(&live), Some(CopyState::Present));
    let id = report.condemnation.unwrap();
    let c = cell.store.condemnation(id).unwrap();
    assert_eq!(c.state, CondemnationState::Purged);
    assert!(c.deleted);
    assert_eq!(c.acknowledged.len(), 2);
    for node in [&a, &b] {
        assert!(cell.nodes.held(node).is_empty(), "told to forget");
        assert_eq!(cell.nodes.forgotten(node), vec![("o1".to_owned(), id)]);
    }
    assert_eq!(report.told, Some(id));
    cell.check_live();

    let again = cell.round(&collector).await;
    assert_eq!(again.outcome, RoundOutcome::Idle);
    assert_eq!(again.told, Some(id), "every round tells the latest purged");
}

#[tokio::test]
async fn a_live_object_is_never_a_candidate() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let (_, live) = cell.publish(name(1), DAY * 30).await;
    // Another record reaches the same object through the same copy.
    let (second, same) = cell.publish(name(1), Duration::ZERO).await;
    assert_eq!(live, same, "a publication reuses the present copy");
    cell.store.release(second);
    let collector = cell.collector("c1", settings(Mode::Enforce));
    // The first round has only the released record to end: it takes no copy and asks no node.
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 0 });
    assert_eq!(cell.store.record_state(second), "purged");
    let ended = cell.store.condemnation(1).unwrap();
    assert!(ended.candidates.is_empty() && ended.acknowledged.is_empty());
    for _ in 0..3 {
        let report = cell.round(&collector).await;
        assert_eq!(report.outcome, RoundOutcome::Idle);
        assert_eq!(report.candidates, 0);
    }
    assert!(cell.exists(&live));
    assert_eq!(cell.store.copy_state(&live), Some(CopyState::Present));
    assert_eq!(cell.store.condemnations_all().len(), 1);
}

#[tokio::test]
async fn a_young_copy_waits_for_the_minimum_age() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let orphan = cell.upload(name(1), MINUTE).await;
    let collector = cell.collector("c1", settings(Mode::Enforce));
    assert_eq!(cell.round(&collector).await.outcome, RoundOutcome::Idle);
    assert!(cell.exists(&orphan));
    cell.set_age(&orphan, DAY);
    assert_eq!(
        cell.round(&collector).await.outcome,
        RoundOutcome::Purged { deleted: 1 }
    );
    assert!(!cell.exists(&orphan));
}

#[tokio::test]
async fn a_copy_a_node_claims_goes_back_to_present() {
    let cell = Cell::new();
    let a = cell.add_node("node-a");
    let (record, held) = cell.publish(name(1), DAY * 2).await;
    cell.store.release(record);
    let other = cell.upload(name(2), DAY * 2).await;
    assert!(
        cell.nodes.claim(&a, &blob(1)),
        "a restore pins what it reads"
    );
    let collector = cell.collector("c1", settings(Mode::Enforce));
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 1 });
    assert_eq!((report.candidates, report.doomed), (2, 1));
    assert!(cell.exists(&held), "a claimed copy is never deleted");
    assert!(!cell.exists(&other));
    assert_eq!(cell.store.copy_state(&held), Some(CopyState::Present));
    // Claimed again in the next round, it stays.
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 0 });
    assert!(cell.exists(&held));
    // Once the node lets go, the copy goes.
    cell.nodes.unclaim(&a, &blob(1));
    assert_eq!(
        cell.round(&collector).await.outcome,
        RoundOutcome::Purged { deleted: 1 }
    );
    assert!(!cell.exists(&held));
}

#[tokio::test]
async fn a_silent_node_delays_its_origin_and_nothing_else() {
    let cell = Cell::new();
    let a = cell.add_node("node-a");
    let b = cell.add_node("node-b");
    let orphan = cell.upload(name(1), DAY * 2).await;
    cell.nodes.set_answering(&b, Answering::Silent);
    let collector = cell.collector("c1", settings(Mode::Enforce));
    for _ in 0..3 {
        let report = cell.round(&collector).await;
        assert_eq!(
            report.outcome,
            RoundOutcome::AwaitingNodes {
                unanswered: vec![b.clone()]
            }
        );
        assert_eq!(report.condemnation, Some(1), "the same condemnation waits");
        assert!(cell.exists(&orphan), "no elapsed time authorizes a delete");
        cell.clock.advance(DAY);
    }
    assert_eq!(cell.store.decisions(), 0);
    assert_eq!(cell.store.copy_state(&orphan), Some(CopyState::Condemned));
    assert_eq!(cell.nodes.held(&a), vec![("o1".to_owned(), 1)]);
    cell.nodes.set_answering(&b, Answering::Yes);
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 1 });
    assert_eq!(report.condemnation, Some(1));
    assert!(!cell.exists(&orphan));
}

#[tokio::test]
async fn an_answer_from_another_incarnation_counts_as_none() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let b = cell.add_node("node-b");
    let orphan = cell.upload(name(1), DAY * 2).await;
    cell.nodes
        .set_answering(&b, Answering::AsAnotherIncarnation);
    let collector = cell.collector("c1", settings(Mode::Enforce));
    let report = cell.round(&collector).await;
    assert_eq!(
        report.outcome,
        RoundOutcome::AwaitingNodes {
            unanswered: vec![b]
        }
    );
    assert!(cell.exists(&orphan));
    assert_eq!(cell.store.decisions(), 0);
}

#[tokio::test]
async fn a_dry_run_records_a_ledger_and_touches_nothing() {
    let cell = Cell::new();
    let a = cell.add_node("node-a");
    let orphan = cell.upload(name(1), DAY * 2).await;
    let collector = cell.collector("c1", settings(Mode::DryRun));
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Ledger { candidates: 1 });
    let c = cell
        .store
        .condemnation(report.condemnation.unwrap())
        .unwrap();
    assert_eq!(c.mode, CondemnationMode::DryRun);
    assert_eq!(c.candidates.len(), 1);
    assert_eq!(c.candidates[0].key, blob(1));
    assert_eq!(c.state, CondemnationState::Purged);
    assert!(!c.deleted);
    assert!(cell.exists(&orphan));
    assert!(cell.nodes.held(&a).is_empty(), "a dry run tells no node");
    assert!(cell.nodes.forgotten(&a).is_empty());
    assert_eq!(report.told, None);
    // Every round records its ledger anew.
    let next = cell.round(&collector).await;
    assert_eq!(next.outcome, RoundOutcome::Ledger { candidates: 1 });
    assert_eq!(next.condemnation, Some(2));
    assert!(cell.exists(&orphan));
}

#[tokio::test]
async fn observe_holds_a_decided_condemnation_for_a_round_and_deletes_nothing() {
    let cell = Cell::new();
    let a = cell.add_node("node-a");
    let orphan = cell.upload(name(1), DAY * 2).await;
    let collector = cell.collector("c1", settings(Mode::Observe));
    let first = cell.round(&collector).await;
    assert_eq!(first.outcome, RoundOutcome::Observing);
    assert_eq!(first.doomed, 1);
    assert_eq!(cell.nodes.held(&a), vec![("o1".to_owned(), 1)]);
    assert_eq!(cell.store.copy_state(&orphan), None);
    assert!(cell.exists(&orphan));

    let second = cell.round(&collector).await;
    assert_eq!(second.gave_up, vec![1]);
    assert_eq!(second.outcome, RoundOutcome::Observing);
    assert_eq!(second.condemnation, Some(2));
    assert_eq!(second.told, Some(1));
    assert_eq!(cell.nodes.held(&a), vec![("o1".to_owned(), 2)]);
    assert!(cell.exists(&orphan), "observe deletes nothing");
    let given_up = cell.store.condemnation(1).unwrap();
    assert_eq!(given_up.state, CondemnationState::Purged);
    assert!(!given_up.deleted);
}

#[tokio::test]
async fn a_switch_to_a_lower_mode_gives_up_without_deleting() {
    let cell = Cell::new();
    let a = cell.add_node("node-a");
    let b = cell.add_node("node-b");
    let (record, copy) = cell.publish(name(1), DAY * 2).await;
    cell.store.release(record);
    cell.nodes.set_answering(&b, Answering::Silent);
    let enforce = cell.collector("c1", settings(Mode::Enforce));
    assert!(matches!(
        cell.round(&enforce).await.outcome,
        RoundOutcome::AwaitingNodes { .. }
    ));
    assert_eq!(cell.store.copy_state(&copy), Some(CopyState::Condemned));
    cell.nodes.set_answering(&b, Answering::Yes);

    let observe = cell.collector("c1", settings(Mode::Observe));
    let report = cell.round(&observe).await;
    assert_eq!(report.gave_up, vec![1]);
    assert_eq!(report.outcome, RoundOutcome::Observing);
    assert!(cell.exists(&copy));
    assert!(!cell.store.condemnation(1).unwrap().deleted);

    let dry = cell.collector("c1", settings(Mode::DryRun));
    let report = cell.round(&dry).await;
    assert_eq!(report.gave_up, vec![2]);
    assert_eq!(report.outcome, RoundOutcome::Ledger { candidates: 1 });
    assert!(cell.exists(&copy));
    assert_eq!(cell.store.copy_state(&copy), Some(CopyState::Present));
    // The nodes held the observed condemnation: a dry run still tells them it is purged.
    assert!(cell.nodes.held(&a).is_empty());
    assert!(cell.nodes.held(&b).is_empty());
}

#[tokio::test]
async fn a_moved_admitted_set_refuses_the_decision_until_every_node_answers() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let orphan = cell.upload(name(1), DAY * 2).await;
    let late = NodeInstanceKey::new("node-c".to_owned(), agentrun_identity::Uuid::now_v7());
    cell.nodes.add(&late);
    cell.store.admit_before_decide(AdmittedNode {
        instance: late.clone(),
        control_address: "http://node-c.cell:7001".to_owned(),
    });
    let collector = cell.collector("c1", settings(Mode::Enforce));
    let report = cell.round(&collector).await;
    assert_eq!(
        report.outcome,
        RoundOutcome::DecisionRefused {
            code: "lifecycle_conflict".to_owned()
        }
    );
    assert!(cell.exists(&orphan));
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 1 });
    assert_eq!(cell.nodes.held(&late), Vec::new());
    assert_eq!(cell.nodes.forgotten(&late), vec![("o1".to_owned(), 1)]);
}

/// A node that is admitted just after the next decision.
fn joins_after_the_decision(cell: &Cell) -> NodeInstanceKey {
    let late = NodeInstanceKey::new("node-c".to_owned(), agentrun_identity::Uuid::now_v7());
    cell.nodes.add(&late);
    cell.store.admit_after_decide(AdmittedNode {
        instance: late.clone(),
        control_address: "http://node-c.cell:7001".to_owned(),
    });
    late
}

#[tokio::test]
async fn what_a_node_admitted_since_the_decision_claims_is_not_deleted() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let read = cell.upload(name(1), DAY * 2).await;
    let orphan = cell.upload(name(2), DAY * 2).await;
    let late = joins_after_the_decision(&cell);
    assert!(cell.nodes.claim(&late, &blob(1)));
    let collector = cell.collector("c1", settings(Mode::Enforce));
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 1 });
    assert_eq!(report.doomed, 2, "both were doomed before the node came");
    assert!(cell.exists(&read), "the node reads it");
    assert!(!cell.exists(&orphan));
    // No later record takes the copy back, and it goes once the node lets go.
    assert_eq!(cell.store.copy_state(&read), Some(CopyState::Deleted));
    assert_eq!(
        cell.round(&collector).await.outcome,
        RoundOutcome::Purged { deleted: 0 }
    );
    assert!(cell.exists(&read));
    cell.nodes.unclaim(&late, &blob(1));
    assert_eq!(
        cell.round(&collector).await.outcome,
        RoundOutcome::Purged { deleted: 1 }
    );
    assert!(!cell.exists(&read));
}

#[tokio::test]
async fn nothing_is_deleted_while_a_node_admitted_since_the_decision_is_silent() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let orphan = cell.upload(name(1), DAY * 2).await;
    let late = joins_after_the_decision(&cell);
    cell.nodes.set_answering(&late, Answering::Silent);
    let collector = cell.collector("c1", settings(Mode::Enforce));
    for _ in 0..3 {
        let report = cell.round(&collector).await;
        assert_eq!(
            report.outcome,
            RoundOutcome::AwaitingNodes {
                unanswered: vec![late.clone()]
            }
        );
        assert!(cell.exists(&orphan));
        cell.clock.advance(DAY);
    }
    // Retired, it reads nothing: the delete goes on without it.
    cell.store.withdraw(&late);
    assert_eq!(
        cell.round(&collector).await.outcome,
        RoundOutcome::Purged { deleted: 1 }
    );
    assert!(!cell.exists(&orphan));
}

/// A collector that dies with its condemnation on record and half of the nodes asked.
#[tokio::test]
async fn the_next_collector_finishes_a_condemnation_that_was_half_delivered() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let b = cell.add_node("node-b");
    let held = cell.upload(name(1), DAY * 2).await;
    let orphan = cell.upload(name(2), DAY * 2).await;
    assert!(cell.nodes.claim(&b, &blob(1)));
    cell.nodes.set_answering(&b, Answering::Silent);
    let first = cell.collector("c1", settings(Mode::Enforce));
    let left = cell.round(&first).await;
    let waiting = RoundOutcome::AwaitingNodes {
        unanswered: vec![b.clone()],
    };
    assert_eq!((left.fence, left.outcome), (Some(1), waiting));
    drop(first);
    cell.nodes.set_answering(&b, Answering::Yes);
    let next = cell.collector("c2", settings(Mode::Enforce));
    assert!(matches!(
        cell.round(&next).await.outcome,
        RoundOutcome::NotHeld { fence: 1, .. }
    ));
    assert_eq!(cell.store.decisions(), 0);
    cell.clock.advance(Duration::from_secs(61));
    let report = cell.round(&next).await;
    assert_eq!((report.fence, report.condemnation), (Some(2), Some(1)));
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 1 });
    assert!(cell.exists(&held), "a node of the second half claims it");
    assert!(!cell.exists(&orphan));
}

#[tokio::test]
async fn an_answer_is_kept_while_another_node_is_awaited() {
    let cell = Cell::new();
    let a = cell.add_node("node-a");
    let b = cell.add_node("node-b");
    let held = cell.upload(name(1), DAY * 2).await;
    let orphan = cell.upload(name(2), DAY * 2).await;
    assert!(cell.nodes.claim(&a, &blob(1)));
    cell.nodes.set_answering(&b, Answering::Silent);
    let collector = cell.collector("c1", settings(Mode::Enforce));
    let waiting = |unanswered: &NodeInstanceKey| RoundOutcome::AwaitingNodes {
        unanswered: vec![unanswered.clone()],
    };
    assert_eq!(cell.round(&collector).await.outcome, waiting(&b));
    // The two never answer in the same round, and the round after ends all the same.
    cell.nodes.set_answering(&a, Answering::Silent);
    cell.nodes.set_answering(&b, Answering::Yes);
    assert_eq!(
        cell.round(&collector).await.outcome,
        RoundOutcome::Purged { deleted: 1 }
    );
    assert!(cell.exists(&held), "the claim of the earlier answer counts");
    assert!(!cell.exists(&orphan));

    // A new incarnation of a node has answered nothing yet.
    cell.nodes.set_answering(&b, Answering::Silent);
    cell.nodes.set_answering(&a, Answering::Yes);
    assert_eq!(cell.round(&collector).await.outcome, waiting(&b));
    cell.store.withdraw(&a);
    let again = cell.add_node("node-a");
    cell.nodes.set_answering(&again, Answering::Silent);
    cell.nodes.set_answering(&b, Answering::Yes);
    assert_eq!(cell.round(&collector).await.outcome, waiting(&again));
    assert!(cell.exists(&held));
}

#[cfg(unix)]
#[tokio::test]
async fn a_delete_that_fails_ends_the_condemnation_and_is_sent_again_by_the_next() {
    use std::os::unix::fs::PermissionsExt;

    let cell = Cell::new();
    cell.add_node("node-a");
    let orphan = cell.upload(name(1), DAY * 2).await;
    let (record, copy) = cell.publish(name(2), DAY * 2).await;
    cell.store.release(record);
    let objects = cell.path_of(&orphan).parent().unwrap().to_owned();
    let mode = |bits| std::fs::Permissions::from_mode(bits);
    std::fs::set_permissions(&objects, mode(0o555)).unwrap();
    if std::fs::write(objects.join("probe"), b"").is_ok() {
        // A superuser writes anywhere: the origin refuses it nothing.
        std::fs::set_permissions(&objects, mode(0o755)).unwrap();
        return;
    }
    let collector = cell.collector("c1", settings(Mode::Enforce));
    let failed = cell.round(&collector).await;
    std::fs::set_permissions(&objects, mode(0o755)).unwrap();
    assert_eq!(failed.outcome, RoundOutcome::DeleteIncomplete { left: 2 });
    assert_eq!(failed.deleted, 0);
    let c = cell.store.condemnation(1).unwrap();
    assert_eq!(c.state, CondemnationState::Purged, "no node waits for it");
    // The decision stands: the store hands neither copy out again.
    for copy in [&orphan, &copy] {
        assert!(cell.exists(copy));
        assert_eq!(cell.store.copy_state(copy), Some(CopyState::Deleted));
    }
    assert_eq!(cell.store.record_state(record), "purged");
    let next = cell.round(&collector).await;
    assert_eq!(next.condemnation, Some(2));
    assert_eq!(next.outcome, RoundOutcome::Purged { deleted: 2 });
    assert!(cell.stored().is_empty());
}

#[tokio::test]
async fn a_round_condemns_at_most_max_candidates_and_the_next_goes_on_from_there() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let mut copies = Vec::new();
    for n in 0..5u32 {
        copies.push(cell.upload(name(n), DAY * (10 - n)).await);
    }
    let mut capped = settings(Mode::Enforce);
    capped.max_candidates = 2;
    let collector = cell.collector("c1", capped);
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 2 });
    assert!(!cell.exists(&copies[0]) && !cell.exists(&copies[1]));
    assert!(cell.exists(&copies[2]));
    cell.round(&collector).await;
    cell.round(&collector).await;
    assert!(cell.stored().is_empty());
}

#[tokio::test]
async fn objects_that_stay_claimed_keep_no_other_out() {
    let cell = Cell::new();
    let node = cell.add_node("node-a");
    let mut claimed = Vec::new();
    for n in 0..6u32 {
        claimed.push(cell.upload(name(n), DAY * 9).await);
        assert!(cell.nodes.claim(&node, &blob(n)));
    }
    let free = cell.upload(name(6), DAY * 2).await;
    let mut capped = settings(Mode::Enforce);
    capped.max_candidates = 2;
    let collector = cell.collector("c1", capped);
    // Three rounds take only what the node claims; the fourth comes to the free one.
    for _ in 0..3 {
        let report = cell.round(&collector).await;
        assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 0 });
        assert!(cell.exists(&free));
    }
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 1 });
    assert!(!cell.exists(&free));
    // It came to the end: the next round starts again at the first key, whose claims have gone.
    for (n, _) in (0u32..).zip(&claimed) {
        cell.nodes.unclaim(&node, &blob(n));
    }
    let report = cell.round(&collector).await;
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 2 });
    assert!(!cell.exists(&claimed[0]) && !cell.exists(&claimed[1]));
    // A collector that starts anew knows of no walk and leaves nothing out either.
    cell.clock.advance(MINUTE * 2);
    let restarted = cell.collector("c2", capped);
    cell.round(&restarted).await;
    cell.round(&restarted).await;
    assert!(cell.stored().is_empty());
}

#[tokio::test]
async fn a_stale_collector_is_passed_over() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let c1 = cell.collector("c1", settings(Mode::Enforce));
    let c2 = cell.collector("c2", settings(Mode::Enforce));
    assert_eq!(cell.round(&c1).await.fence, Some(1));
    assert_eq!(
        cell.round(&c2).await.outcome,
        RoundOutcome::NotHeld {
            holder: "c1".to_owned(),
            fence: 1
        }
    );
    cell.clock.advance(Duration::from_secs(61));
    assert_eq!(cell.round(&c2).await.fence, Some(2));
    assert_eq!(
        cell.round(&c1).await.outcome,
        RoundOutcome::NotHeld {
            holder: "c2".to_owned(),
            fence: 2
        }
    );
}

/// The copies of `objects` in the order the fenced delete sends them.
fn sorted(copies: impl IntoIterator<Item = CopyKey>) -> Vec<CopyKey> {
    let mut v: Vec<CopyKey> = copies.into_iter().collect();
    v.sort();
    v
}

#[tokio::test]
async fn a_republication_during_a_delete_keeps_its_new_copy() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let (record, k1) = cell.publish(name(1), DAY * 2).await;
    cell.store.release(record);
    let mut one_by_one = settings(Mode::Enforce);
    one_by_one.delete_concurrency = 1;
    let collector = Arc::new(cell.collector("c1", one_by_one));
    // Claim 1 opens the round; claim 2 is the read before the first delete batch.
    let (reached, release) = cell.store.stall_claim("c1", 2);
    let running = {
        let collector = Arc::clone(&collector);
        tokio::spawn(async move { collector.round().await })
    };
    reached.notified().await;
    let decided = cell.store.condemnation(1).unwrap();
    assert_eq!(decided.state, CondemnationState::Decided);
    assert_eq!(decided.doomed, vec![blob(1)]);
    // The object is published again: the store refuses the condemned copy, so a new one is made.
    assert_eq!(cell.store.present_copy(&name(1)), None);
    let (republished, k2) = cell.publish(name(1), Duration::ZERO).await;
    assert_ne!(k1, k2);
    release.notify_one();
    let report = running.await.unwrap().unwrap();
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 1 });
    assert!(!cell.exists(&k1));
    assert!(cell.exists(&k2), "the republished copy is a new key");
    assert!(cell.store.records()[&republished].live);
    cell.check_live();
}

#[tokio::test]
async fn the_delayed_old_collector_deletes_nothing_it_should_not() {
    let cell = Cell::new();
    let a = cell.add_node("node-a");
    // An archive X1 whose record was released: its copies, K among them.
    let mut x1 = Vec::new();
    let mut ids = Vec::new();
    for n in 1..=3u32 {
        let (id, copy) = cell.publish(name(n), DAY * 2).await;
        ids.push(id);
        x1.push(copy);
    }
    for id in ids {
        cell.store.release(id);
    }
    let order = sorted(x1.clone());
    let k1 = *order.last().unwrap();
    let k_object = copy_object(&k1);
    let k_name = match k1 {
        CopyKey::Object(copy) => copy.name,
        CopyKey::Root(_) => unreachable!(),
    };

    // Step 1: C1 condemns and starts deleting, one copy a batch. Step 2: it stalls before its
    // second batch.
    let mut one_by_one = settings(Mode::Enforce);
    one_by_one.delete_concurrency = 1;
    let c1 = Arc::new(cell.collector("c1", one_by_one));
    let (stalled, resume) = cell.store.stall_claim("c1", 3);
    let running = {
        let c1 = Arc::clone(&c1);
        tokio::spawn(async move { c1.round().await })
    };
    stalled.notified().await;
    assert!(!cell.exists(&order[0]), "C1's first batch landed");
    assert!(cell.exists(&k1));
    // The decision is committed: whoever deletes the bytes and when, the copy is gone.
    assert_eq!(cell.store.copy_state(&k1), Some(CopyState::Deleted));

    // Step 3: past C1's lease, C2 takes the tenure with a higher fence, deletes, purges and
    // tells the nodes.
    cell.clock.advance(Duration::from_secs(75));
    let c2 = cell.collector("c2", settings(Mode::Enforce));
    let report = cell.round(&c2).await;
    assert_eq!(report.fence, Some(2));
    assert_eq!(
        report.condemnation,
        Some(1),
        "C2 finishes C1's condemnation"
    );
    // All three are sent again: which of them C1 deleted, nothing says.
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 3 });
    assert!(!cell.exists(&k1));
    assert_eq!(cell.store.copy_state(&k1), Some(CopyState::Deleted));
    assert!(cell.nodes.held(&a).is_empty());

    // Step 4: K is published again: the store refuses K.c1, so the node uploads K.c2.
    let (republished, k2) = cell.publish(k_name, Duration::ZERO).await;
    assert_ne!(k2, k1);
    assert_eq!(copy_object(&k2), k_object);

    // Step 5: C1 wakes; its read before the next batch finds C2's higher fence and it sends
    // nothing. A delete it had already sent lands on K.c1, and cannot reach K.c2.
    resume.notify_one();
    let late = running.await.unwrap().unwrap();
    assert_eq!(
        late.outcome,
        RoundOutcome::TenureLost {
            holder: "c2".to_owned(),
            fence: 2
        }
    );
    assert_eq!(
        cell.origin.delete(&k1.key(), None).await.unwrap(),
        DeleteOutcome::Absent
    );
    assert!(cell.exists(&k2), "the ready record's copy exists");
    let records = cell.store.records();
    assert!(records[&republished].live);
    assert_eq!(records[&republished].copies, vec![k2]);
    cell.check_live();
}

/// A seeded generator: the same seed takes the same steps.
struct Steps(u64);

impl Steps {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Copies of each claimed object when its claim started: none of them may go while it lasts.
type Claims = BTreeMap<(usize, String), BTreeSet<CopyKey>>;

fn check_claims(cell: &Cell, claims: &Claims) {
    for ((node, object), copies) in claims {
        for copy in copies {
            assert!(
                cell.exists(copy),
                "node {node}'s claimed copy {copy} of {object} was deleted"
            );
        }
    }
}

fn copies_of(cell: &Cell, object: &str) -> BTreeSet<CopyKey> {
    cell.stored()
        .into_iter()
        .filter(|c| copy_object(c) == object)
        .collect()
}

/// One walk; answers the copies its rounds deleted before the final collection.
async fn random_walk(seed: u64) -> usize {
    let cell = Cell::new();
    let nodes = [cell.add_node("node-a"), cell.add_node("node-b")];
    let a = cell.collector("ca", settings(Mode::Enforce));
    let b_enforce = cell.collector("cb", settings(Mode::Enforce));
    let b_observe = cell.collector("cb", settings(Mode::Observe));
    let mut steps = Steps(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut claims: Claims = BTreeMap::new();
    let mut live: Vec<u64> = Vec::new();
    let mut deleted = 0;
    for _ in 0..60 {
        match steps.below(10) {
            0 | 1 => {
                let n = u32::try_from(steps.below(8)).unwrap();
                let age = if steps.below(2) == 0 {
                    DAY * 2
                } else {
                    Duration::ZERO
                };
                let (id, _) = cell.publish(name(n), age).await;
                live.push(id);
            }
            2 => {
                if !live.is_empty() {
                    let i = usize::try_from(steps.below(live.len() as u64)).unwrap();
                    cell.store.release(live.swap_remove(i));
                }
            }
            3 => {
                let n = u32::try_from(steps.below(8)).unwrap();
                cell.upload(name(n), DAY * 2).await;
            }
            4 => cell.age_all(DAY),
            5 => {
                let node = usize::try_from(steps.below(2)).unwrap();
                let object = blob(u32::try_from(steps.below(8)).unwrap());
                let existing = copies_of(&cell, &object);
                if !claims.contains_key(&(node, object.clone()))
                    && cell.nodes.claim(&nodes[node], &object)
                {
                    claims.insert((node, object), existing);
                }
            }
            6 => {
                if let Some(key) = claims
                    .keys()
                    .nth(usize::try_from(steps.below(claims.len().max(1) as u64)).unwrap())
                    .cloned()
                {
                    cell.nodes.unclaim(&nodes[key.0], &key.1);
                    claims.remove(&key);
                }
            }
            7 => {
                let node = &nodes[usize::try_from(steps.below(2)).unwrap()];
                let answering = if steps.below(4) == 0 {
                    Answering::Silent
                } else {
                    Answering::Yes
                };
                cell.nodes.set_answering(node, answering);
            }
            8 => {
                let collector = match steps.below(3) {
                    0 => &a,
                    1 => &b_enforce,
                    _ => &b_observe,
                };
                deleted += cell.round(collector).await.deleted;
            }
            _ => cell.clock.advance(Duration::from_secs(70)),
        }
        cell.check_live();
        check_claims(&cell, &claims);
    }
    // Everything let go, every node answering: collection converges to an empty origin.
    for id in live {
        cell.store.release(id);
    }
    for (node, object) in claims.keys() {
        cell.nodes.unclaim(&nodes[*node], object);
    }
    for node in &nodes {
        cell.nodes.set_answering(node, Answering::Yes);
    }
    cell.age_all(DAY * 3);
    for _ in 0..4 {
        cell.clock.advance(Duration::from_secs(70));
        let report = cell.round(&a).await;
        assert!(
            !matches!(report.outcome, RoundOutcome::NotHeld { .. }),
            "seed {seed}: {report:?}"
        );
    }
    assert!(
        cell.stored().is_empty(),
        "seed {seed}: left {:?}",
        cell.stored()
    );
    deleted
}

#[tokio::test]
async fn random_walks_never_delete_a_live_or_claimed_copy() {
    let mut deleted = 0;
    for seed in 1..=24 {
        deleted += random_walk(seed).await;
    }
    assert!(
        deleted > 0,
        "the walks deleted copies while records and claims came and went"
    );
}

#[tokio::test]
async fn what_the_origin_lost_is_uploaded_again_by_the_next_publication() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let mut copies = Vec::new();
    for n in 1..=7 {
        copies.push(cell.publish(name(n), DAY * 2).await.1);
    }
    cell.upload_roots().await;
    // Every copy was committed long before the listing.
    cell.clock.advance(DAY);
    for lost in [&copies[1], &copies[5]] {
        std::fs::remove_file(cell.path_of(lost)).unwrap();
    }
    let collector = cell.collector("c1", settings(Mode::Enforce));
    let report = cell.round(&collector).await;
    assert_eq!((report.lost, report.deleted), (Some(2), 0));
    for (n, copy) in copies.iter().enumerate() {
        let state = if [1, 5].contains(&n) {
            CopyState::Lost
        } else {
            CopyState::Present
        };
        assert_eq!(cell.store.copy_state(copy), Some(state));
    }
    let broken = |after: Option<String>| {
        let store = Arc::clone(&cell.store);
        async move { store.lost_artifacts("o1", after.as_deref()).await.unwrap() }
    };
    let page = broken(None).await;
    assert_eq!(page.artifacts.len(), 2);
    assert_eq!(page.artifacts[0].objects, 1);
    assert_eq!(page.next, None);

    // The next record of the object has a copy that is there; an earlier one still lacks its own.
    let (_, again) = cell.publish(name(2), Duration::ZERO).await;
    assert_ne!(again, copies[1]);
    assert!(cell.exists(&again));
    assert_eq!(cell.store.present_copy(&name(2)), Some(again));
    assert_eq!(broken(None).await.artifacts.len(), 2);

    // It is compared once a day.
    cell.upload_roots().await;
    std::fs::remove_file(cell.path_of(&copies[0])).unwrap();
    assert_eq!(cell.round(&collector).await.lost, None);
    cell.clock.advance(DAY);
    assert_eq!(cell.round(&collector).await.lost, Some(1));
}

#[tokio::test]
async fn a_copy_committed_while_the_origin_is_listed_is_not_lost() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let (_, young) = cell.publish(name(1), Duration::ZERO).await;
    cell.publish(name(2), Duration::ZERO).await;
    // As a listing begun before the upload ended finds it.
    std::fs::remove_file(cell.path_of(&young)).unwrap();
    let collector = cell.collector("c1", settings(Mode::DryRun));
    assert_eq!(cell.round(&collector).await.lost, Some(0));
    assert_eq!(cell.store.copy_state(&young), Some(CopyState::Present));
}

#[tokio::test]
async fn an_origin_that_lists_nothing_is_not_taken_for_one_that_lost_everything() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let (_, copy) = cell.publish(name(1), DAY * 2).await;
    cell.clock.advance(DAY);
    std::fs::remove_file(cell.path_of(&copy)).unwrap();
    let collector = cell.collector("c1", settings(Mode::DryRun));
    assert_eq!(cell.round(&collector).await.lost, None);
    assert_eq!(cell.store.copy_state(&copy), Some(CopyState::Present));
}

#[tokio::test]
async fn a_comparison_that_fails_on_the_way_marks_nothing_and_is_done_again() {
    let cell = Cell::new();
    cell.add_node("node-a");
    let mut copies = Vec::new();
    for n in 1..=7 {
        copies.push(cell.publish(name(n), DAY * 2).await.1);
    }
    cell.upload_roots().await;
    cell.clock.advance(DAY);
    std::fs::remove_file(cell.path_of(&copies[0])).unwrap();
    let collector = cell.collector("c1", settings(Mode::DryRun));
    // The lost copy is on the first of five pages, and the last is not answered.
    cell.store.copy_pages.store(4, Ordering::SeqCst);
    assert_eq!(cell.round(&collector).await.lost, None);
    assert_eq!(cell.store.copy_state(&copies[0]), Some(CopyState::Present));
    cell.store.copy_pages.store(usize::MAX, Ordering::SeqCst);
    assert_eq!(cell.round(&collector).await.lost, Some(1));
    assert_eq!(cell.store.copy_state(&copies[0]), Some(CopyState::Lost));
}
