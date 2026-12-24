//! The notices owed to nodes: writers that owe side by side do not meet, and a late answer
//! forgets nothing but the notice it was given for.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_store::logic::{anchors, archives, notices};
use agentrun_cp_store::metrics::{METRICS, RerunCause};
use agentrun_cp_store::watch::{self, Backlog};
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::{NodeNotice, NodeNoticeKind, NodeNoticeRequest};
use serde_json::json;
use support::*;

const NOTICES: &str = "/internal/v1/node-notices";

/// The fork child a test calls `name`.
fn child(name: &str) -> String {
    let n = name.bytes().fold(0, |n, b| n * 256 + u128::from(b));
    sandbox("tagaaaaa", n)
}

fn cancel(subject: &str, node_instance: u128) -> NodeNoticeRequest {
    NodeNoticeRequest {
        kind: NodeNoticeKind::CancelForkChild,
        subject: child(subject),
        node_id: "node-a".to_owned(),
        instance_uid: Some(instance(node_instance)),
        tenant_id: TENANT.to_owned(),
    }
}

fn owed(h: &Harness) -> Vec<NodeNotice> {
    h.read(|tx| notices::page(tx, 0, 1_000)).unwrap().notices
}

fn answered(notice: &NodeNotice) -> String {
    format!(
        "{NOTICES}/{}?kind={}&subject={}&node_id={}",
        notice.notice_id, notice.notice.kind, notice.notice.subject, notice.notice.node_id
    )
}

#[tokio::test]
async fn deletes_of_archived_sandboxes_never_wait_for_each_other_s_notice() {
    const SANDBOXES: usize = 64;
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sandboxes: Vec<_> = (1..=SANDBOXES as u128)
        .map(|n| sandbox("tagaaaaa", n))
        .collect();
    let mut deletes = Vec::new();
    for (sandbox_id, n) in sandboxes.iter().zip(1..) {
        let commit = Commit::new(sandbox_id, 0, n);
        let request = boundary::from_value(commit.body(&a)).unwrap();
        h.write(|tx| archives::commit(tx, &request)).unwrap();
        deletes.push(
            boundary::from_value(json!({
                "command": "delete",
                "expect": {"kind": "archived", "artifact_id": commit.artifact_id(), "tenancy": "0"},
                "reason": "killed",
                "operation_id": null,
                "source": null,
                "restore_spec": null,
                "expires_at": 0
            }))
            .unwrap(),
        );
    }
    let reruns = || METRICS.reruns_total.get(RerunCause::Contended);
    let before = reruns();
    for result in h.race(SANDBOXES, |i, tx| {
        anchors::put(tx, &sandboxes[i], &deletes[i])
    }) {
        result.unwrap();
    }
    assert_eq!(reruns(), before);
    let owed = owed(&h);
    assert_eq!(owed.len(), SANDBOXES);
    assert!(owed.windows(2).all(|w| w[0].notice_id < w[1].notice_id));
}

#[tokio::test]
async fn one_notice_owed_by_many_at_once_is_one_row() {
    let h = Harness::new();
    for result in h.race(16, |_, tx| notices::owe(tx, &cancel("s1", 1))) {
        result.unwrap();
    }
    assert_eq!(owed(&h).len(), 1);
}

#[tokio::test]
async fn a_late_answer_forgets_no_newer_notice() {
    let h = Harness::new();
    h.write(|tx| notices::owe(tx, &cancel("s1", 1))).unwrap();
    let first = owed(&h).remove(0);
    for _ in 0..2 {
        let answer = h.delete(&answered(&first), ADMIN).await;
        assert_eq!(answer.status.as_u16(), 204);
        assert!(owed(&h).is_empty());
    }
    // The next notice never has the number of one that is gone.
    h.write(|tx| notices::owe(tx, &cancel("s1", 1))).unwrap();
    let second = owed(&h).remove(0);
    assert!(second.notice_id > first.notice_id);
    let answer = h.delete(&answered(&first), ADMIN).await;
    assert_eq!(answer.status.as_u16(), 204);
    assert_eq!(owed(&h), std::slice::from_ref(&second));
    // The number with another subject beside it is not this notice.
    let mut other = second.clone();
    other.notice.subject = child("s2");
    let answer = h.delete(&answered(&other), ADMIN).await;
    assert_eq!(answer.status.as_u16(), 204);
    assert_eq!(owed(&h), std::slice::from_ref(&second));
    // A cancel for the node's next incarnation is a new notice, which the old one's answer keeps.
    h.write(|tx| notices::owe(tx, &cancel("s1", 2))).unwrap();
    h.delete(&answered(&second), ADMIN).await;
    let third = owed(&h);
    assert_eq!(third.len(), 1);
    assert_eq!(third[0].notice.instance_uid, Some(instance(2)));
}

#[tokio::test]
async fn what_waits_is_counted_by_what_it_waits_for() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    h.write(|tx| notices::owe(tx, &cancel("one", 1))).unwrap();
    h.clock.advance(30_000);
    h.write(|tx| notices::owe(tx, &cancel("two", 1))).unwrap();
    h.post(
        "/internal/v1/operations",
        API,
        create_operation(op(1), TENANT, "k", "a"),
    )
    .await
    .expect(201);
    let kinds = |found: &watch::Waiting| -> Vec<(Backlog, i64)> {
        let counted = found.counts.iter().copied();
        counted.filter(|(_, rows)| *rows > 0).collect()
    };
    let found = h.read(watch::waiting).unwrap();
    assert_eq!(
        kinds(&found),
        [(Backlog::OpenOperations, 1), (Backlog::Notices, 2)]
    );
    assert_eq!(found.oldest_notice_ms, 30_000);
    h.clock.advance(60_000);
    let found = h.read(watch::waiting).unwrap();
    assert!(kinds(&found).contains(&(Backlog::OverdueOperations, 1)));
}
