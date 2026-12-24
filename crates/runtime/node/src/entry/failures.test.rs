#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use agentrun_identity::{OperationId, SandboxId, Uuid};
use agentrun_node_store::{FailureReportRow, NodeState, WriterUse};

use crate::subsystems::ArchiveAnswer;
use crate::testing::{FakeNode, Heard, mutation};
use crate::{HandoffFailure, HandoffOutcome, PauseRequest};

const ASK_AGAIN_MS: i64 = 10_000;

fn request(archived: bool) -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived,
    }
}

/// A paused sandbox whose archive the store abandoned: its operation waits for the word.
fn abandoned(node: &FakeNode) -> SandboxId {
    let id = node.create();
    node.engine().pause(id, request(true)).unwrap();
    let answer = Some(ArchiveAnswer::Abandoned);
    node.archives.answers.lock().push(answer);
    id
}

/// Runs the archives and the publication jobs until nothing moves.
fn settle(node: &FakeNode) {
    for _ in 0..4 {
        node.engine().run_archives();
        for status in node.engine().owed_publications().unwrap() {
            node.engine().turn_publication(status.artifact_id).unwrap();
        }
    }
}

fn owed(node: &FakeNode) -> Option<i64> {
    let store = node.engine().store().node();
    store.read(|view| view.next_failure_report()).unwrap()
}

fn owe(node: &FakeNode, report: &FailureReportRow) {
    let store = node.engine().store().node();
    store
        .write(WriterUse::StepRecords, |txn| txn.put_failure_report(report))
        .unwrap();
}

fn told(node: &FakeNode) -> Vec<(SandboxId, String)> {
    std::mem::take(&mut *node.archives.failures.lock())
}

#[test]
fn a_failure_is_told_until_the_cell_has_taken_it_and_a_restart_forgets_none() {
    let mut node = FakeNode::new();
    let answers = [Heard::Refused, Heard::AnswerLost];
    node.archives.failure_answers.lock().extend(answers);
    let id = abandoned(&node);
    settle(&node);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
    // The cell answered 503. The archive is gone and the word is still owed.
    assert_eq!(told(&node), []);
    let next = owed(&node).expect("the word is owed");
    assert_eq!(next, node.engine().now_ms() + ASK_AGAIN_MS);
    assert_eq!(node.engine().report_failures(), 0, "not due yet");
    node.restart();
    assert_eq!(owed(&node), Some(next));
    // The word arrives and the answer is lost: the node cannot know, and says it once more.
    let word = [(id, "publication_failed".to_owned())];
    node.clock.advance(ASK_AGAIN_MS);
    node.engine().run_archives();
    assert_eq!(told(&node), word);
    assert!(owed(&node).is_some());
    node.clock.advance(ASK_AGAIN_MS);
    node.engine().run_archives();
    assert_eq!(told(&node), word, "the same word");
    // The cell has taken it: nothing is owed, and nothing more is said.
    assert_eq!(owed(&node), None);
    node.clock.advance(3_600_000);
    node.engine().run_archives();
    assert_eq!(told(&node), []);
}

#[test]
fn a_cell_that_does_not_answer_is_asked_once_a_pass_and_one_open_word_holds_up_no_other() {
    let node = FakeNode::new();
    for _ in 0..3 {
        abandoned(&node);
    }
    node.archives
        .failure_answers
        .lock()
        .push_back(Heard::Refused);
    settle(&node);
    assert_eq!(told(&node), [], "the first got no answer: the rest waits");
    assert!(node.archives.failure_answers.lock().is_empty());
    // The cell answers for the first that it is not done with it, and takes the others.
    node.archives
        .failure_answers
        .lock()
        .push_back(Heard::NotYet);
    node.clock.advance(ASK_AGAIN_MS);
    assert_eq!(node.engine().report_failures(), 2);
    assert_eq!(told(&node).len(), 2);
    node.clock.advance(ASK_AGAIN_MS);
    assert_eq!(node.engine().report_failures(), 0, "asked once a minute");
    node.clock.advance(50_000);
    assert_eq!(node.engine().report_failures(), 1);
    assert_eq!(told(&node).len(), 1);
    assert_eq!(owed(&node), None);
}

#[test]
fn a_rollback_that_said_nothing_is_told_by_the_sandbox_s_row() {
    let node = FakeNode::new();
    let (running, paused, ended) = (node.create(), node.create(), node.create());
    node.engine().pause(paused, request(false)).unwrap();
    node.engine().kill(ended, mutation()).unwrap();
    let now = node.engine().now_ms();
    for id in [running, paused, ended] {
        let migration = OperationId::from_uuid(Uuid::now_v7());
        let report = super::of_rollback(migration, id, "target_failed", now).unwrap();
        owe(&node, &report);
    }
    // The rollback has its time to say it.
    assert_eq!(node.engine().report_failures(), 0);
    node.clock.advance(120_000);
    assert_eq!(node.engine().report_failures(), 3);
    let mut told = node.archives.handoff_failures.lock().clone();
    told.sort_by_key(|(id, _)| [running, paused, ended].iter().position(|of| of == id));
    let left = |outcome| HandoffFailure {
        reason: "target_failed",
        outcome,
    };
    assert_eq!(
        told,
        [
            (running, left(HandoffOutcome::RunningOnSource)),
            (paused, left(HandoffOutcome::PausedOnSource)),
            (ended, left(HandoffOutcome::Ended)),
        ]
    );
}

#[test]
fn a_word_written_again_while_it_was_sent_is_sent_as_it_was_written() {
    let node = FakeNode::new();
    let id = node.create();
    let migration = OperationId::from_uuid(Uuid::now_v7());
    let now = node.engine().now_ms();
    let before = super::of_rollback(migration, id, "aborted", now).unwrap();
    owe(&node, &before);
    let failure = HandoffFailure {
        reason: "aborted",
        outcome: HandoffOutcome::PausedOnSource,
    };
    let after = super::of_handoff(migration, id, failure, now).unwrap();
    owe(&node, &after);
    // The pass that read the first of them ends.
    node.engine().record_told(&before, None).unwrap();
    assert_eq!(node.engine().report_failures(), 1);
    assert_eq!(*node.archives.handoff_failures.lock(), [(id, failure)]);
}

#[test]
fn the_loop_sends_a_word_as_soon_as_it_is_owed() {
    let node = FakeNode::with(Default::default(), |settings| {
        settings.sweep_interval = Duration::from_secs(3_600);
        settings.agent_probe_period = Duration::from_secs(3_600);
    });
    let background = node.engine().start_background().unwrap();
    let id = abandoned(&node);
    let began = Instant::now();
    while node.archives.failures.lock().is_empty() {
        assert!(began.elapsed() < Duration::from_secs(5), "it was not sent");
        std::thread::sleep(Duration::from_millis(1));
    }
    background.stop();
    assert_eq!(told(&node), [(id, "publication_failed".to_owned())]);
    assert_eq!(owed(&node), None);
}
