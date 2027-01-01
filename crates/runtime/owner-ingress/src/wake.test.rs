use std::sync::Arc;
use std::time::Duration;

use agentrun_node_channel::net::v1 as wire;
use tokio::sync::mpsc;

use super::*;
use crate::support::{run, sandbox};

fn linked() -> (Arc<ControlLink>, mpsc::Receiver<wire::FromNet>) {
    let link = Arc::new(ControlLink::new());
    let (sender, receiver) = mpsc::channel(16);
    link.attach(1, sender);
    (link, receiver)
}

fn ask_of(message: wire::FromNet) -> wire::Resume {
    match message.message {
        Some(wire::from_net::Message::Resume(resume)) => resume,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn requests_of_one_pause_join_one_ask_and_take_its_run() {
    let (link, mut asks) = linked();
    let wakes = Arc::new(Wakes::new(Duration::from_secs(5)));
    let mut waiting = Vec::new();
    for _ in 0..3 {
        let (wakes, link) = (Arc::clone(&wakes), Arc::clone(&link));
        waiting.push(tokio::spawn(async move {
            wakes.wake(&link, sandbox(1), run(1, 1)).await
        }));
    }
    let ask = ask_of(asks.recv().await.unwrap());
    assert_eq!(ask.sandbox_id, sandbox(1).to_string());
    assert_eq!(ask.paused_tenancy, 1);
    assert_eq!(ask.paused_execution_id, vec![1; 16]);
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(asks.try_recv().is_err(), "one ask for one pause");
    wakes.resumed(wire::Resumed {
        ask: ask.ask,
        outcome: Some(wire::resumed::Outcome::Resumed(wire::ResumedTo {
            tenancy: 2,
            execution_id: vec![2; 16],
        })),
    });
    for waiter in waiting {
        assert_eq!(waiter.await.unwrap().unwrap(), Some(run(2, 2)));
    }
    assert_eq!(wakes.in_flight(), 0);
}

#[tokio::test]
async fn a_refused_resume_answers_its_mapped_code() {
    let (link, mut asks) = linked();
    let wakes = Arc::new(Wakes::new(Duration::from_secs(5)));
    for (refused, code, retry) in [
        (
            wire::ResumeRefused {
                reason: "x".into(),
                retry_after_ms: None,
                explicit_resume_required: true,
            },
            DataPlaneCode::ExplicitResumeRequired,
            None,
        ),
        (
            wire::ResumeRefused {
                reason: "busy".into(),
                retry_after_ms: Some(2_500),
                explicit_resume_required: false,
            },
            DataPlaneCode::OwnerUnavailable,
            Some(3),
        ),
        (
            wire::ResumeRefused {
                reason: "gone".into(),
                retry_after_ms: Some(0),
                explicit_resume_required: false,
            },
            DataPlaneCode::OwnerUnavailable,
            Some(1),
        ),
        (
            wire::ResumeRefused {
                reason: "disk on fire".into(),
                retry_after_ms: None,
                explicit_resume_required: false,
            },
            DataPlaneCode::OwnerUnavailable,
            Some(1),
        ),
    ] {
        let waiter = {
            let (wakes, link) = (Arc::clone(&wakes), Arc::clone(&link));
            tokio::spawn(async move { wakes.wake(&link, sandbox(1), run(1, 1)).await })
        };
        let ask = ask_of(asks.recv().await.unwrap());
        wakes.resumed(wire::Resumed {
            ask: ask.ask,
            outcome: Some(wire::resumed::Outcome::Refused(refused)),
        });
        let refusal = waiter.await.unwrap().unwrap_err();
        assert_eq!(refusal.data_plane_code(), Some(code));
        assert_eq!(refusal.retry_after_secs(), retry);
    }
}

#[tokio::test]
async fn no_connection_or_no_answer_is_unavailable() {
    let wakes = Wakes::new(Duration::from_millis(30));
    let unlinked = ControlLink::new();
    let refusal = wakes
        .wake(&unlinked, sandbox(1), run(1, 1))
        .await
        .unwrap_err();
    assert_eq!(
        refusal.data_plane_code(),
        Some(DataPlaneCode::OwnerUnavailable)
    );

    let (link, mut asks) = linked();
    let refusal = wakes.wake(&link, sandbox(1), run(1, 1)).await.unwrap_err();
    assert_eq!(
        refusal.data_plane_code(),
        Some(DataPlaneCode::OwnerUnavailable)
    );
    let first = ask_of(asks.recv().await.unwrap());
    // The stale flight is replaced: the next request asks again.
    let _ = wakes.wake(&link, sandbox(1), run(1, 1)).await;
    let second = ask_of(asks.recv().await.unwrap());
    assert_ne!(first.ask, second.ask);
}

#[tokio::test]
async fn a_lost_connection_abandons_every_flight() {
    let (link, mut asks) = linked();
    let wakes = Arc::new(Wakes::new(Duration::from_secs(5)));
    let waiter = {
        let (wakes, link) = (Arc::clone(&wakes), Arc::clone(&link));
        tokio::spawn(async move { wakes.wake(&link, sandbox(1), run(1, 1)).await })
    };
    let _ = asks.recv().await.unwrap();
    wakes.abandon_all();
    let refusal = waiter.await.unwrap().unwrap_err();
    assert_eq!(
        refusal.data_plane_code(),
        Some(DataPlaneCode::OwnerUnavailable)
    );
    // An answer to an abandoned ask is ignored.
    wakes.resumed(wire::Resumed {
        ask: 1,
        outcome: None,
    });
}
