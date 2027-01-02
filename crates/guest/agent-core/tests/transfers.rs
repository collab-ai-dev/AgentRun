//! File transfers over in-memory connections: credit, atomic commit, take-over after a lost
//! connection, the remembered end, downloads within the host's credit.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_agent_core::AnswerData;
use agentrun_agent_state::AgentBounds;
use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::{
    DownloadOpened, EndTransferFrame, FileKind, FileStatResponse, GuestFrame, HostFrame,
    TransferResult, UploadOpened,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::{Answer, Client, Event, agent};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn upload(path: &str, commit: &str) -> Option<Value> {
    Some(json!({
        "path": path,
        "direction": {"kind": "upload", "commit": commit},
        "digest": "sha256",
    }))
}

fn opened(answer: &Answer) -> UploadOpened {
    assert_eq!(answer.operation, "upload_opened");
    serde_json::from_value(answer.payload.clone().unwrap()).unwrap()
}

async fn until_ended(client: &mut Client, transfer: u64) -> (Vec<Event>, TransferResult) {
    let mut others = Vec::new();
    loop {
        match client.next().await {
            Some(Event::Control(GuestFrame::TransferEnded(ended))) => {
                assert_eq!(ended.transfer_id, transfer);
                return (others, ended.result);
            }
            Some(Event::Control(GuestFrame::TransferFailed(failed))) => {
                panic!("the transfer failed: {failed:?}")
            }
            Some(other) => others.push(other),
            None => panic!("the connection ended"),
        }
    }
}

#[tokio::test]
async fn an_atomic_upload_commits_after_its_last_byte_with_its_digest() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("file.bin");
    std::fs::write(&target, b"old contents").unwrap();
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "up-1",
            "open_transfer",
            upload(target.to_str().unwrap(), "atomic"),
        )
        .await;
    let open = opened(&client.answer(id).await);
    assert_eq!(open.offset, 0);
    assert_eq!(open.credit, 2 << 20);
    let body: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    client
        .file_input(open.transfer_id, 0, &body[..60_000], false)
        .await;
    // Until the last byte, the target is untouched.
    assert_eq!(std::fs::read(&target).unwrap(), b"old contents");
    client
        .file_input(open.transfer_id, 60_000, &body[60_000..], true)
        .await;
    let (_, result) = until_ended(&mut client, open.transfer_id).await;
    assert_eq!(result.bytes, 100_000);
    assert_eq!(
        result.sha256.as_deref(),
        Some(hex(&Sha256::digest(&body)).as_str())
    );
    assert_eq!(std::fs::read(&target).unwrap(), body);
    // No temporary file is left beside it.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    // An open with the key of an upload that ended answers its result.
    let id = client
        .request(
            "up-1",
            "open_transfer",
            upload(target.to_str().unwrap(), "atomic"),
        )
        .await;
    let answer = client.answer(id).await;
    assert_eq!(answer.operation, "upload_completed");
    let remembered: TransferResult = serde_json::from_value(answer.payload.unwrap()).unwrap();
    assert_eq!(remembered, result);
}

#[tokio::test]
async fn bytes_past_the_credit_end_the_upload() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("f");
    let bounds = AgentBounds {
        upload_window: 16,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "k",
            "open_transfer",
            upload(target.to_str().unwrap(), "atomic"),
        )
        .await;
    let open = opened(&client.answer(id).await);
    assert_eq!(open.credit, 16);
    client
        .file_input(open.transfer_id, 0, &[7u8; 17], false)
        .await;
    match client.next().await {
        Some(Event::Control(GuestFrame::TransferFailed(failed))) => {
            assert_eq!(failed.transfer_id, open.transfer_id);
            assert_eq!(failed.error.code, AgentErrorCode::InvalidRequest);
        }
        other => panic!("{other:?}"),
    }
    // The failed atomic upload left the target absent and no temporary file.
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    // Its key is free again.
    let id = client
        .request(
            "k",
            "open_transfer",
            upload(target.to_str().unwrap(), "atomic"),
        )
        .await;
    assert_eq!(client.answer(id).await.operation, "upload_opened");
}

#[tokio::test]
async fn credit_rises_as_bytes_are_written() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("f");
    let bounds = AgentBounds {
        upload_window: 1024,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "k",
            "open_transfer",
            upload(target.to_str().unwrap(), "in_place"),
        )
        .await;
    let open = opened(&client.answer(id).await);
    let mut credit = open.credit;
    let mut sent = 0u64;
    let total = 10 * 1024u64;
    while sent < total {
        let end = credit.min(total);
        if end > sent {
            let chunk = vec![b'a'; (end - sent) as usize];
            client
                .file_input(open.transfer_id, sent, &chunk, end == total)
                .await;
            sent = end;
            continue;
        }
        match client.next().await {
            Some(Event::FileCredit { id, up_to }) => {
                assert_eq!(id, open.transfer_id);
                assert!(up_to > credit);
                credit = up_to;
            }
            other => panic!("{other:?}"),
        }
    }
    let (_, result) = until_ended(&mut client, open.transfer_id).await;
    assert_eq!(result.bytes, total);
    assert_eq!(std::fs::read(&target).unwrap().len() as u64, total);
}

#[tokio::test]
async fn an_upload_outlives_its_connection_and_is_taken_over_from_the_bytes_held() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("f");
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut first = Client::connect(&agent);
    first.hello().await;
    let id = first
        .request(
            "resume",
            "open_transfer",
            upload(target.to_str().unwrap(), "atomic"),
        )
        .await;
    let open = opened(&first.answer(id).await);
    first
        .file_input(open.transfer_id, 0, b"hello ", false)
        .await;
    // A probe after the bytes: the reader applied them before it. The credit the written bytes
    // raise may come before its answer or after.
    let probe = first.request("p", "probe", None).await;
    let mut others = Vec::new();
    first.outcome(probe, &mut others).await.unwrap();
    assert!(
        others.iter().all(|event| matches!(
            event,
            Event::FileCredit { id, .. } if *id == open.transfer_id
        )),
        "frames before the answer: {others:?}"
    );
    drop(first);
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let mut second = Client::connect(&agent);
    second.hello().await;
    let id = second
        .request(
            "resume",
            "open_transfer",
            upload(target.to_str().unwrap(), "atomic"),
        )
        .await;
    let taken = opened(&second.answer(id).await);
    assert_eq!(taken.transfer_id, open.transfer_id);
    assert_eq!(taken.offset, 6);
    // A resend of bytes held is skipped.
    second
        .file_input(taken.transfer_id, 0, b"hello world", true)
        .await;
    let (_, result) = until_ended(&mut second, taken.transfer_id).await;
    assert_eq!(result.bytes, 11);
    assert_eq!(std::fs::read(&target).unwrap(), b"hello world");
}

#[tokio::test]
async fn an_in_place_upload_keeps_or_cuts_the_file_as_asked() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("f");
    std::fs::write(&target, b"0123456789").unwrap();
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let payload = json!({
        "path": target.to_str().unwrap(),
        "direction": {"kind": "upload", "commit": "in_place", "truncate": false},
    });
    let id = client.request("a", "open_transfer", Some(payload)).await;
    let open = opened(&client.answer(id).await);
    client.file_input(open.transfer_id, 0, b"ab", true).await;
    let (_, result) = until_ended(&mut client, open.transfer_id).await;
    assert_eq!(result.sha256, None);
    assert_eq!(std::fs::read(&target).unwrap(), b"ab23456789");
}

#[tokio::test]
async fn an_upload_is_refused_where_its_file_cannot_be() {
    let dir = tempfile::tempdir().unwrap();
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "a",
            "open_transfer",
            upload(dir.path().to_str().unwrap(), "in_place"),
        )
        .await;
    assert_eq!(
        client.refusal(id).await.code,
        AgentErrorCode::InvalidRequest
    );
    let missing = dir.path().join("none/f");
    let id = client
        .request(
            "b",
            "open_transfer",
            upload(missing.to_str().unwrap(), "atomic"),
        )
        .await;
    assert_eq!(client.refusal(id).await.code, AgentErrorCode::NotFound);
    let id = client
        .request("c", "open_transfer", upload("relative/path", "atomic"))
        .await;
    assert_eq!(
        client.refusal(id).await.code,
        AgentErrorCode::InvalidRequest
    );
    let payload = json!({
        "path": dir.path().join("x").to_str().unwrap(),
        "direction": {"kind": "upload", "commit": "atomic", "truncate": false},
    });
    let id = client.request("d", "open_transfer", Some(payload)).await;
    assert_eq!(
        client.refusal(id).await.code,
        AgentErrorCode::InvalidRequest
    );
}

#[tokio::test]
async fn a_download_moves_only_within_the_hosts_credit() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("big");
    let body: Vec<u8> = (0..600_000u32).map(|i| (i % 253) as u8).collect();
    std::fs::write(&source, &body).unwrap();
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "d",
            "open_transfer",
            Some(json!({
                "path": source.to_str().unwrap(),
                "direction": {"kind": "download", "window": 100_000},
                "digest": "sha256",
            })),
        )
        .await;
    let answer = client.answer(id).await;
    assert_eq!(answer.operation, "download_opened");
    let open: DownloadOpened = serde_json::from_value(answer.payload.unwrap()).unwrap();
    assert_eq!((open.offset, open.size), (0, 600_000));
    let mut received = Vec::new();
    while received.len() < 100_000 {
        match client.next().await {
            Some(Event::FileOutput { id, offset, data }) => {
                assert_eq!(id, open.transfer_id);
                assert_eq!(offset as usize, received.len());
                received.extend_from_slice(&data);
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(received.len(), 100_000);
    assert!(
        client
            .quiet_for(std::time::Duration::from_millis(100))
            .await
    );
    client.file_credit(open.transfer_id, 600_000).await;
    let (others, result) = until_ended(&mut client, open.transfer_id).await;
    for event in others {
        let Event::FileOutput { offset, data, .. } = event else {
            panic!("{event:?}")
        };
        assert_eq!(offset as usize, received.len());
        received.extend_from_slice(&data);
    }
    assert_eq!(received, body);
    assert_eq!(result.bytes, 600_000);
    assert_eq!(
        result.sha256.as_deref(),
        Some(hex(&Sha256::digest(&body)).as_str())
    );
}

#[tokio::test]
async fn a_download_from_an_offset_for_a_length() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("f");
    std::fs::write(&source, b"0123456789").unwrap();
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "d",
            "open_transfer",
            Some(json!({
                "path": source.to_str().unwrap(),
                "direction": {"kind": "download", "offset": 3, "length": 4, "window": 1000},
            })),
        )
        .await;
    let open: DownloadOpened =
        serde_json::from_value(client.answer(id).await.payload.unwrap()).unwrap();
    let (others, result) = until_ended(&mut client, open.transfer_id).await;
    assert_eq!(
        others,
        vec![Event::FileOutput {
            id: open.transfer_id,
            offset: 3,
            data: bytes::Bytes::from_static(b"3456")
        }]
    );
    assert_eq!(result.bytes, 4);
}

#[tokio::test]
async fn open_transfers_are_bounded_and_a_detached_upload_is_reclaimed_first() {
    let dir = tempfile::tempdir().unwrap();
    let bounds = AgentBounds {
        open_transfers: 1,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut first = Client::connect(&agent);
    first.hello().await;
    let a = dir.path().join("a");
    let id = first
        .request("a", "open_transfer", upload(a.to_str().unwrap(), "atomic"))
        .await;
    first.answer(id).await;
    // At the cap, with the one upload attached: refused.
    let b = dir.path().join("b");
    let id = first
        .request("b", "open_transfer", upload(b.to_str().unwrap(), "atomic"))
        .await;
    assert_eq!(
        first.refusal(id).await.code,
        AgentErrorCode::ResourceExhausted
    );
    drop(first);
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    // Detached, it is reclaimed for the next open.
    let mut second = Client::connect(&agent);
    second.hello().await;
    let id = second
        .request("b", "open_transfer", upload(b.to_str().unwrap(), "atomic"))
        .await;
    assert_eq!(second.answer(id).await.operation, "upload_opened");
    // The reclaimed upload's key starts afresh.
    let id = second
        .request("a", "open_transfer", upload(a.to_str().unwrap(), "atomic"))
        .await;
    assert_eq!(
        second.refusal(id).await.code,
        AgentErrorCode::ResourceExhausted
    );
}

#[tokio::test]
async fn a_stat_answers_a_paths_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("f");
    std::fs::write(&file, b"12345").unwrap();
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "s",
            "stat_file",
            Some(json!({"path": file.to_str().unwrap()})),
        )
        .await;
    let answer = client.answer(id).await;
    assert_eq!(answer.operation, "file_stat");
    let stat: FileStatResponse = serde_json::from_value(answer.payload.unwrap()).unwrap();
    assert_eq!(stat.size, 5);
    assert_eq!(stat.kind, FileKind::Regular);
    let id = client
        .request(
            "s",
            "stat_file",
            Some(json!({"path": dir.path().join("none").to_str().unwrap()})),
        )
        .await;
    assert_eq!(client.refusal(id).await.code, AgentErrorCode::NotFound);
}

#[tokio::test]
async fn an_upload_goes_to_the_connection_that_asks_last_and_the_one_before_hears_so() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("f");
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut first = Client::connect(&agent);
    first.hello().await;
    let mut second = Client::connect(&agent);
    second.hello().await;
    let open = upload(target.to_str().unwrap(), "atomic");
    let id = first.request("k", "open_transfer", open.clone()).await;
    let transfer = opened(&first.answer(id).await).transfer_id;
    let id = second.request("k", "open_transfer", open).await;
    assert_eq!(opened(&second.answer(id).await).transfer_id, transfer);
    match first.next().await {
        Some(Event::Control(GuestFrame::TransferFailed(failed))) => {
            assert_eq!(failed.transfer_id, transfer);
            assert_eq!(failed.error.code, AgentErrorCode::Conflict);
        }
        other => panic!("{other:?}"),
    }
    // What the first had on its way touches nothing and is answered no more.
    first.file_input(transfer, 0, b"late", true).await;
    let id = first.request("p", "probe", None).await;
    assert_eq!(first.answer(id).await.operation, "alive");
    second.file_input(transfer, 0, b"good", true).await;
    until_ended(&mut second, transfer).await;
    assert_eq!(std::fs::read(&target).unwrap(), b"good");
    // One that never was is refused.
    first.file_input(1000, 0, b"x", false).await;
    match first.next().await {
        Some(Event::Control(GuestFrame::TransferFailed(failed))) => {
            assert_eq!(failed.error.code, AgentErrorCode::NotFound);
        }
        other => panic!("{other:?}"),
    }
}

/// The peer ended its side: a download goes to its end without more credit, and an upload whose
/// last byte came is committed and answered.
#[tokio::test]
async fn a_client_that_ended_its_side_gets_its_file_and_its_result() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("big");
    std::fs::write(&source, vec![5u8; 300_000]).unwrap();
    let target = dir.path().join("f");
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "u",
            "open_transfer",
            upload(target.to_str().unwrap(), "atomic"),
        )
        .await;
    let up = opened(&client.answer(id).await).transfer_id;
    let id = client
        .request(
            "d",
            "open_transfer",
            Some(json!({
                "path": source.to_str().unwrap(),
                "direction": {"kind": "download", "window": 1},
            })),
        )
        .await;
    let down: DownloadOpened =
        serde_json::from_value(client.answer(id).await.payload.unwrap()).unwrap();
    client.file_input(up, 0, b"whole", true).await;
    client.close().await;
    let (mut read, mut ended) = (0, Vec::new());
    while let Some(event) = client.next().await {
        match event {
            Event::FileOutput { data, .. } => read += data.len(),
            Event::FileCredit { .. } => {}
            Event::Control(GuestFrame::TransferEnded(end)) => ended.push(end.transfer_id),
            other => panic!("{other:?}"),
        }
    }
    ended.sort_unstable();
    assert_eq!(ended, [up, down.transfer_id]);
    assert_eq!(read, 300_000);
    assert_eq!(std::fs::read(&target).unwrap(), b"whole");
}

/// An upload without its last byte waits for a connection that has more, although the one it had
/// still gets other work.
#[tokio::test]
async fn an_unfinished_upload_of_a_client_that_ended_its_side_is_for_others() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("f");
    let bounds = AgentBounds {
        open_transfers: 1,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "u",
            "open_transfer",
            upload(target.to_str().unwrap(), "atomic"),
        )
        .await;
    client.answer(id).await;
    let held = client.request("a", "get_application", None).await;
    client.close().await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let mut other = Client::connect(&agent);
    other.hello().await;
    let next = dir.path().join("next");
    let id = other
        .request(
            "n",
            "open_transfer",
            upload(next.to_str().unwrap(), "atomic"),
        )
        .await;
    assert_eq!(other.answer(id).await.operation, "upload_opened");
    agent.platform().gate.notify_one();
    assert_eq!(client.answer(held).await.operation, "application");
}

/// A client gives up a transfer: an atomic upload leaves its target as it was and its key is free, a
/// download sends no more, and neither has an answer.
#[tokio::test]
async fn a_client_gives_its_transfers_up() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("big");
    std::fs::write(&source, vec![5u8; 300_000]).unwrap();
    let target = dir.path().join("f");
    std::fs::write(&target, b"before").unwrap();
    let bounds = AgentBounds {
        open_transfers: 2,
        ..AgentBounds::DEFAULT
    };
    let (agent, _) = agent(bounds);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let to = || upload(target.to_str().unwrap(), "atomic");
    let id = client.request("u", "open_transfer", to()).await;
    let up = opened(&client.answer(id).await).transfer_id;
    client.file_input(up, 0, b"half", false).await;
    let download = json!({
        "path": source.to_str().unwrap(),
        "direction": {"kind": "download", "window": 1},
    });
    let id = client.request("d", "open_transfer", Some(download)).await;
    // The upload's credit may rise before the answer comes.
    let answer = client.outcome(id, &mut Vec::new()).await.unwrap();
    let down: DownloadOpened = serde_json::from_value(answer.payload.unwrap()).unwrap();
    for transfer_id in [up, down.transfer_id, 99] {
        client
            .send(&HostFrame::EndTransfer(EndTransferFrame { transfer_id }))
            .await;
    }
    client.file_credit(down.transfer_id, u64::MAX).await;
    client.file_input(up, 4, b"more", true).await;
    let heard = tokio::time::timeout(std::time::Duration::from_millis(200), async {
        let mut bytes = 0;
        loop {
            match client.next().await {
                Some(Event::FileOutput { data, .. }) => bytes += data.len(),
                Some(Event::FileCredit { .. }) => {}
                other => panic!("{other:?}"),
            }
            assert!(bytes <= 1, "a download that was given up went on");
        }
    });
    assert!(heard.await.is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"before");
    // Both places are free, and the upload's key starts anew.
    let id = client.request("u", "open_transfer", to()).await;
    let again = opened(&client.answer(id).await);
    assert_eq!(again.offset, 0);
    assert_ne!(again.transfer_id, up);
}

#[tokio::test]
async fn bytes_before_an_answer_come_in_their_order_and_end_with_it() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    for (id, whole) in [("w1", true), ("breaks-off", false)] {
        let request = client
            .request(id, "diff_workspace", Some(json!({"workspace_id": id})))
            .await;
        let mut frames = Vec::new();
        let outcome = client.outcome(request, &mut frames).await;
        let mut read = Vec::new();
        for frame in frames {
            let Event::ResponseData { id, offset, data } = frame else {
                panic!("another frame: {frame:?}");
            };
            assert_eq!((id, offset), (request, read.len() as u64));
            assert!(data.len() <= AnswerData::CHUNK);
            read.extend_from_slice(&data);
        }
        assert_eq!(read.len(), AnswerData::CHUNK + 4);
        assert!(read.ends_with(b"aend"));
        match outcome {
            Ok(answer) => {
                assert!(whole);
                assert_eq!(answer.operation, "workspace_diff");
                let bytes = answer.payload.unwrap()["bytes"].as_u64();
                assert_eq!(bytes, Some(read.len() as u64));
            }
            Err(error) => {
                assert!(!whole);
                assert_eq!(error.code, AgentErrorCode::Internal);
            }
        }
    }
}
