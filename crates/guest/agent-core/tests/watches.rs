//! File watches over in-memory connections: whose events come where, the bound, and their end with
//! the connection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Duration;

use agentrun_agent_core::{Agent, FileChange};
use agentrun_agent_state::AgentBounds;
use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::{FileWatchEvent, GuestFrame, WatchEventKind};
use serde_json::json;
use support::{Client, Event, FakePlatform, WAIT, agent};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

/// Has the guest's next file watch tell what is sent here.
fn script(agent: &Agent<FakePlatform>) -> UnboundedSender<Vec<FileChange>> {
    let (tell, told) = unbounded_channel();
    agent.platform().watches.lock().push(told);
    tell
}

fn change(kind: WatchEventKind, path: &str) -> FileChange {
    FileChange {
        kind,
        path: path.to_owned(),
    }
}

async fn watch(client: &mut Client, path: &str) -> u64 {
    let id = client
        .request("w", "watch_files", Some(json!({"path": path})))
        .await;
    let answer = client.answer(id).await;
    assert_eq!(answer.operation, "file_watch_started");
    answer.payload.unwrap()["watch_id"].as_u64().unwrap()
}

async fn event(client: &mut Client) -> FileWatchEvent {
    match client.next().await {
        Some(Event::Control(GuestFrame::FileWatchEvent(frame))) => frame.event,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn each_watch_tells_its_changes_in_their_order() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let first = script(&agent);
    // Before the watch is answered: its events come behind the answer.
    first
        .send(vec![
            change(WatchEventKind::Created, "/a/x"),
            change(WatchEventKind::Modified, "/a/x"),
        ])
        .unwrap();
    let a = watch(&mut client, "/a").await;
    for kind in [WatchEventKind::Created, WatchEventKind::Modified] {
        let told = event(&mut client).await;
        assert_eq!(
            (told.kind, told.path.as_str(), told.watch_id),
            (kind, "/a/x", a)
        );
    }
    let second = script(&agent);
    let b = watch(&mut client, "/b").await;
    assert_ne!(a, b);
    for (tell, path, id) in [(&second, "/b/y", b), (&first, "/a/z", a)] {
        tell.send(vec![change(WatchEventKind::Removed, path)])
            .unwrap();
        let told = event(&mut client).await;
        assert_eq!((told.path.as_str(), told.watch_id), (path, id));
    }
    // One that breaks takes nothing else with it.
    drop(first);
    let id = client.request("p", "probe", None).await;
    assert_eq!(client.answer(id).await.operation, "alive");
}

#[tokio::test]
async fn watches_are_bounded_and_end_with_their_connection() {
    let (agent, _) = agent(AgentBounds {
        watches: 1,
        ..AgentBounds::DEFAULT
    });
    let mut client = Client::connect(&agent);
    client.hello().await;
    let held = script(&agent);
    watch(&mut client, "/a").await;
    let mut other = Client::connect(&agent);
    other.hello().await;
    let _next = script(&agent);
    let asks = Some(json!({"path": "/b"}));
    let id = other.request("w", "watch_files", asks.clone()).await;
    let refused = other.refusal(id).await;
    assert_eq!(refused.code, AgentErrorCode::ResourceExhausted);

    // The peer ends its side: a watch has no end of its own that the connection would wait for.
    client.close().await;
    assert_eq!(client.next().await, None);
    tokio::time::timeout(WAIT, held.closed()).await.unwrap();
    let freed = async {
        loop {
            let id = other.request("w", "watch_files", asks.clone()).await;
            match other.outcome(id, &mut Vec::new()).await {
                Ok(answer) => break answer,
                Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        }
    };
    let answer = tokio::time::timeout(WAIT, freed).await.unwrap();
    assert_eq!(answer.operation, "file_watch_started");
}
