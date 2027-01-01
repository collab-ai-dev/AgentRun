//! Uploads and downloads under credit, and stats.

#![allow(clippy::unwrap_used, clippy::expect_used)]
// The stand-in platform runs on Unix paths.
#![cfg(unix)]

mod support;

use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::agent::v1::{self as pb, host_envelope};
use agentrun_guest_wire::operations::{
    AgentResponse, EndTransferFrame, FileKind, GuestFrame, HostFrame,
};
use agentrun_windows_agent::Port;
use bytes::Bytes;
use serde_json::json;
use support::{Client, Received, connect, ready, request};

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("agentrun-windows-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn file_input(transfer_id: u64, offset: u64, data: &[u8], eof: bool) -> host_envelope::Payload {
    host_envelope::Payload::FileInput(pb::FileInput {
        transfer_id,
        data: Bytes::copy_from_slice(data),
        eof,
        offset,
    })
}

#[test]
fn an_atomic_upload_commits_and_a_retry_answers_its_result() {
    let (agent, mut client) = ready();
    let dir = temp_dir("upload");
    let path = dir.join("file.bin");
    std::fs::write(&path, b"old").unwrap();
    let open = request(json!({
        "operation": "open_transfer",
        "payload": {
            "path": path.to_str().unwrap(),
            "direction": {"kind": "upload", "commit": "atomic"},
            "digest": "sha256"
        }
    }));
    let Ok(AgentResponse::UploadOpened(opened)) = client.call("up", open.clone()) else {
        panic!("not opened");
    };
    assert_eq!((opened.offset, opened.credit), (0, 1 << 20));
    let body: Vec<u8> = (0..(600u32 << 10)).map(|i| (i % 253) as u8).collect();
    let chunks: Vec<&[u8]> = body.chunks(200 << 10).collect();
    let send = |client: &mut Client, index: usize| {
        let offset = (index * (200 << 10)) as u64;
        let last = index + 1 == chunks.len();
        client.send_binary(file_input(opened.transfer_id, offset, chunks[index], last));
    };
    send(&mut client, 0);
    send(&mut client, 1);
    // More than a quarter of the window is written: the credit rises with it.
    let Some(Received::FileCredit { up_to, .. }) = client.next() else {
        panic!("no credit");
    };
    assert!(up_to > opened.credit);
    send(&mut client, 2);
    let result = loop {
        match client.next().unwrap() {
            Received::FileCredit { .. } => {}
            Received::Control(GuestFrame::TransferEnded(ended)) => break ended.result,
            other => panic!("unexpected {other:?}"),
        }
    };
    assert_eq!(result.bytes, body.len() as u64);
    assert_eq!(std::fs::read(&path).unwrap(), body);
    // An open with the key of the ended upload answers its result.
    let mut retry = connect(&agent, Port::Agent);
    retry.hello().1.unwrap();
    let Ok(AgentResponse::UploadCompleted(again)) = retry.call("up", open) else {
        panic!("not answered");
    };
    assert_eq!(again, result);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn bytes_past_the_credit_fail_the_upload() {
    let (_agent, mut client) = ready();
    let dir = temp_dir("credit");
    let path = dir.join("f");
    let open = request(json!({
        "operation": "open_transfer",
        "payload": {"path": path.to_str().unwrap(), "direction": {"kind": "upload", "commit": "in_place"}}
    }));
    let Ok(AgentResponse::UploadOpened(opened)) = client.call("k", open) else {
        panic!("not opened");
    };
    client.send_binary(file_input(opened.transfer_id, 5, b"gap", false));
    let Some(Received::Control(GuestFrame::TransferFailed(failed))) = client.next() else {
        panic!("not failed");
    };
    assert_eq!(failed.transfer_id, opened.transfer_id);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_download_moves_within_credit_and_a_stat_answers() {
    let (_agent, mut client) = ready();
    let dir = temp_dir("download");
    let path = dir.join("data");
    let body: Vec<u8> = (0..300_000u32).map(|i| (i % 7) as u8).collect();
    std::fs::write(&path, &body).unwrap();
    let open = request(json!({
        "operation": "open_transfer",
        "payload": {
            "path": path.to_str().unwrap(),
            "direction": {"kind": "download", "offset": 100, "window": 1000},
        }
    }));
    let Ok(AgentResponse::DownloadOpened(opened)) = client.call("d", open) else {
        panic!("not opened");
    };
    assert_eq!((opened.offset, opened.size), (100, body.len() as u64));
    let mut received = Vec::new();
    let mut granted = false;
    let ended = loop {
        match client.next().unwrap() {
            Received::FileOutput { offset, data, .. } => {
                assert_eq!(offset, 100 + received.len() as u64);
                received.extend(data);
                if !granted {
                    // The window held the first bytes back; one grant releases the rest.
                    assert!(received.len() <= 1000);
                    client.send_binary(host_envelope::Payload::FileCredit(pb::FileCredit {
                        transfer_id: opened.transfer_id,
                        up_to: u64::MAX,
                    }));
                    granted = true;
                }
            }
            Received::Control(GuestFrame::TransferEnded(ended)) => break ended,
            other => panic!("unexpected {other:?}"),
        }
    };
    assert_eq!(received, &body[100..]);
    assert_eq!(ended.result.bytes, (body.len() - 100) as u64);
    let stat = client.call(
        "s",
        request(json!({"operation": "stat_file", "payload": {"path": path.to_str().unwrap()}})),
    );
    let Ok(AgentResponse::FileStat(stat)) = stat else {
        panic!("no stat");
    };
    assert_eq!(
        (stat.kind, stat.size, stat.mode),
        (FileKind::Regular, body.len() as u64, None)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

fn upload_to(path: &std::path::Path) -> agentrun_guest_wire::AgentRequest {
    request(json!({
        "operation": "open_transfer",
        "payload": {
            "path": path.to_str().unwrap(),
            "direction": {"kind": "upload", "commit": "atomic"}
        }
    }))
}

/// Uploads that lost their client keep no place that another needs, and one that a client gives up
/// keeps none at all.
#[test]
fn an_upload_that_nobody_ends_keeps_no_place() {
    let (agent, mut client) = ready();
    let dir = temp_dir("places");
    let most = agent.bounds().open_transfers;
    for turn in 0..most {
        let opened = client.call(
            &format!("a{turn}"),
            upload_to(&dir.join(format!("a{turn}"))),
        );
        opened.unwrap();
    }
    let more = client.call("more", upload_to(&dir.join("more")));
    assert_eq!(more.unwrap_err().code, AgentErrorCode::ResourceExhausted);
    // Every other request of the connection goes on.
    client.send(&HostFrame::EndTransfer(EndTransferFrame { transfer_id: 1 }));
    client.call("more", upload_to(&dir.join("more"))).unwrap();
    // The bytes that were on their way to it are no error.
    client.send_binary(file_input(1, 0, b"late", false));
    assert!(
        client
            .call("probe", request(json!({"operation": "probe"})))
            .is_ok()
    );
    drop(client);
    let mut next = connect(&agent, Port::Agent);
    next.hello().1.unwrap();
    for turn in 0..most {
        let mut tries = 0;
        // The connection before ends on a thread of its own.
        while let Err(error) = next.call(
            &format!("b{turn}-{tries}"),
            upload_to(&dir.join(format!("b{turn}"))),
        ) {
            assert_eq!(error.code, AgentErrorCode::ResourceExhausted);
            tries += 1;
            assert!(tries < 500, "the places never came back");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// A peer that ended only its side hears how its upload ended, and gets the whole of a download
/// that it can grant nothing more.
#[test]
fn a_peer_that_ended_its_side_still_gets_everything() {
    let (agent, mut client) = ready();
    let dir = temp_dir("half");
    let path = dir.join("f");
    let Ok(AgentResponse::UploadOpened(opened)) = client.call("up", upload_to(&path)) else {
        panic!("not opened");
    };
    let body = vec![7u8; 500_000];
    client.send_binary(file_input(opened.transfer_id, 0, &body, true));
    client.stream.shutdown(std::net::Shutdown::Write).unwrap();
    let ended = client.next().expect("the end was not told");
    let Received::Control(GuestFrame::TransferEnded(ended)) = ended else {
        panic!("unexpected {ended:?}");
    };
    assert_eq!(ended.result.bytes, 500_000);
    assert_eq!(client.next(), None);

    let mut reader = connect(&agent, Port::Agent);
    reader.hello().1.unwrap();
    let open = request(json!({
        "operation": "open_transfer",
        "payload": {
            "path": path.to_str().unwrap(), "direction": {"kind": "download", "window": 1000}
        }
    }));
    reader.request("down", open);
    reader.stream.shutdown(std::net::Shutdown::Write).unwrap();
    let mut got = 0;
    loop {
        match reader.next().expect("the download was cut") {
            Received::FileOutput { data, .. } => got += data.len(),
            Received::Control(GuestFrame::TransferEnded(_)) => break,
            Received::Control(GuestFrame::Response(_)) => {}
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(got, body.len());
    std::fs::remove_dir_all(dir).unwrap();
}
