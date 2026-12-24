use agentrun_internal_api::models::NodeNoticeRequest;

use super::*;
use crate::testkit::{Rig, node_record};

fn notice(id: u64, kind: NodeNoticeKind, node: &str, instance: Option<u128>) -> NodeNotice {
    NodeNotice {
        notice_id: id,
        notice: NodeNoticeRequest {
            kind,
            subject: format!("subject-{id}"),
            node_id: node.to_owned(),
            instance_uid: instance
                .map(|n| agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(n))),
            tenant_id: "tenant01".to_owned(),
        },
        created_at: 0,
    }
}

#[test]
fn a_release_goes_to_the_newest_admitted_incarnation() {
    let registry = Registry::from_records(vec![
        node_record("n1", 1, false),
        node_record("n1", 5, true),
        node_record("n1", 3, true),
    ]);
    let Route::Send(t) = route(
        &notice(1, NodeNoticeKind::ReleaseKeptCopy, "n1", None),
        &registry,
    ) else {
        panic!("sent");
    };
    assert_eq!(
        t.instance_uid,
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(5))
    );
    assert_eq!(
        route(
            &notice(1, NodeNoticeKind::ReleaseKeptCopy, "n9", None),
            &registry
        ),
        Route::Keep
    );
}

#[test]
fn a_cancel_goes_to_its_exact_incarnation_or_is_forgotten() {
    let registry = Registry::from_records(vec![
        node_record("n1", 1, false),
        node_record("n1", 2, true),
    ]);
    assert_eq!(
        route(
            &notice(1, NodeNoticeKind::CancelForkChild, "n1", Some(1)),
            &registry
        ),
        Route::Forget
    );
    assert!(matches!(
        route(
            &notice(1, NodeNoticeKind::CancelForkChild, "n1", Some(2)),
            &registry
        ),
        Route::Send(_)
    ));
}

#[tokio::test]
async fn answered_notices_are_forgotten_and_the_rest_kept() {
    let rig = Rig::new();
    let held = rig.hold().await;
    rig.store.state.lock().notices = vec![
        notice(1, NodeNoticeKind::ReleaseKeptCopy, "n1", None),
        notice(2, NodeNoticeKind::CancelForkChild, "n1", Some(1)),
        notice(3, NodeNoticeKind::CancelForkChild, "n1", Some(9)),
        notice(4, NodeNoticeKind::ReleaseKeptCopy, "gone", None),
    ];
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    assert_eq!(
        run(&rig.ctx, &registry, &mut NoticeMemory::default(), held)
            .await
            .unwrap(),
        3
    );
    assert_eq!(rig.store.state.lock().forgotten, vec![1, 2, 3]);
    assert_eq!(
        rig.nodes.state.lock().releases,
        vec![("n1".to_owned(), "subject-1".to_owned())]
    );
    assert_eq!(
        rig.nodes.state.lock().cancels,
        vec![("n1".to_owned(), "subject-2".to_owned())]
    );
}

#[tokio::test]
async fn an_unanswered_release_is_kept() {
    let rig = Rig::new();
    let held = rig.hold().await;
    rig.store.state.lock().notices = vec![notice(1, NodeNoticeKind::ReleaseKeptCopy, "n1", None)];
    rig.nodes.state.lock().release_fails = true;
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    assert_eq!(
        run(&rig.ctx, &registry, &mut NoticeMemory::default(), held)
            .await
            .unwrap(),
        0
    );
    assert!(rig.store.state.lock().forgotten.is_empty());
}

#[tokio::test]
async fn notices_nobody_answers_delay_the_others_by_a_round_and_hide_none() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let full = u64::from(PAGE) * PAGES as u64;
    let kept = |id| notice(id, NodeNoticeKind::ReleaseKeptCopy, "gone", None);
    rig.store.state.lock().notices = (1..=full)
        .map(kept)
        .chain([notice(
            full + 1,
            NodeNoticeKind::ReleaseKeptCopy,
            "n1",
            None,
        )])
        .collect();
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let mut memory = NoticeMemory::default();
    let mut round = async || run(&rig.ctx, &registry, &mut memory, held).await.unwrap();
    assert_eq!(round().await, 0);
    assert_eq!(round().await, 1);
    // It starts over: one that the first rounds read is read again.
    rig.store.state.lock().notices[0].notice.node_id = "n1".to_owned();
    assert_eq!(round().await, 1);
    assert_eq!(rig.store.state.lock().forgotten, vec![full + 1, 1]);
}
