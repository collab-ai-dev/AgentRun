//! A guest whose disk stands still: what waits for it holds up nothing else.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use agentrun_agent_state::AgentBounds;
use agentrun_guest_wire::operations::{
    ExecAccepted, GuestFrame, HostFrame, KillExecutionFrame, UploadOpened,
};
use serde_json::{Value, json};

use support::{Client, Event, agent};

fn sleeper() -> Option<Value> {
    Some(json!({"argv": ["sleep"]}))
}

/// The upload whose bytes wait takes the whole of its window, and what stands behind it on its own
/// connection is served.
#[tokio::test]
async fn a_kill_behind_a_full_upload_is_carried_out() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("f");
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let disk = Arc::clone(&agent.platform().disk);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client.request("x", "execute", sleeper()).await;
    let answer = client.answer(id).await.payload.unwrap();
    let running: ExecAccepted = serde_json::from_value(answer).unwrap();
    let upload = json!({
        "path": target.to_str().unwrap(),
        "direction": {"kind": "upload", "commit": "in_place"},
        "digest": "none",
    });
    let id = client.request("u", "open_transfer", Some(upload)).await;
    let answer = client.answer(id).await.payload.unwrap();
    let open: UploadOpened = serde_json::from_value(answer).unwrap();

    let still = disk.hold();
    let piece = vec![7u8; 256 * 1024];
    let mut sent = 0;
    while sent < open.credit {
        let more = piece.len().min((open.credit - sent) as usize);
        client
            .file_input(open.transfer_id, sent, &piece[..more], false)
            .await;
        sent += more as u64;
    }
    disk.stands(1).await;
    client
        .send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id: running.execution_id,
            grace_ms: None,
        }))
        .await;
    let (_, _, exit) = tokio::time::timeout(Duration::from_secs(20), client.until_exit())
        .await
        .expect("the kill waits for no disk");
    assert!(matches!(exit, GuestFrame::Exit(_)));

    drop(still);
    client.file_input(open.transfer_id, sent, b"", true).await;
    loop {
        match client.next().await {
            Some(Event::FileCredit { .. }) => {}
            Some(Event::Control(GuestFrame::TransferEnded(ended))) => {
                assert_eq!(ended.result.bytes, sent);
                break;
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(std::fs::metadata(&target).unwrap().len(), sent);
}

/// Every thread for file work waits for the disk: a thaw, which ends such a wait, has a thread of
/// its own, and a start needs none.
#[test]
fn a_thaw_and_a_start_need_no_thread_of_the_pool() {
    const THREADS: u32 = 3;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(THREADS as usize)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (agent, _) = agent(AgentBounds::DEFAULT);
        let disk = Arc::clone(&agent.platform().disk);
        let still = disk.hold();
        let mut waits = Client::connect(&agent);
        waits.hello().await;
        for n in 0..THREADS {
            let path = Some(json!({"path": "/"}));
            waits.request(&format!("s{n}"), "stat_file", path).await;
        }
        disk.stands(THREADS).await;

        let mut other = Client::connect(&agent);
        let served = async {
            other.hello().await;
            let thaw = Some(json!({"generation": 1}));
            let id = other.request("t", "thaw_guest", thaw).await;
            assert_eq!(other.answer(id).await.operation, "guest_thawed");
            let id = other.request("x", "execute", sleeper()).await;
            assert_eq!(other.answer(id).await.operation, "exec_accepted");
        };
        tokio::time::timeout(Duration::from_secs(20), served)
            .await
            .expect("neither waits for the pool");

        drop(still);
        for _ in 0..THREADS {
            match waits.next().await {
                Some(Event::Control(GuestFrame::Response(_))) => {}
                other => panic!("{other:?}"),
            }
        }
    });
}
