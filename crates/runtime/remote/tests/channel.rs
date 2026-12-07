//! The remote channel end to end over its Unix socket: the peer check, the mixed-version rule,
//! `Watch`, an open's handoff with its device's descriptor and its record wakes, background
//! work, `List` and `Close`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::io::Read;
use std::time::Duration;

use agentrun_node_channel::remote::v1::{self as wire, answer, backing_message, request};
use agentrun_remote::records::backing::MemoryBackingOwner;
use prost::Message;
use support::{Client, FileDriver, ask, memory_spec, root_spec, sandbox, start};

#[tokio::test(flavor = "multi_thread")]
async fn hello_answers_a_serving_process() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("remote.sock");
    let process = start(
        dir.path(),
        &socket,
        FileDriver::new(&dir.path().join("dev"), 1),
        7,
    )
    .await;
    let answer::Answer::Hello(status) = ask(&socket, request::Request::Hello(wire::Hello {})).await
    else {
        panic!("hello answers a status");
    };
    assert_eq!(status.pid, 7);
    assert_eq!(status.phase, wire::Phase::Serving as i32);
    assert_eq!(
        status.devices,
        Some(wire::DeviceRecovery::ReattachWorker as i32)
    );
    process.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_watch_beats_until_its_connection_closes() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("remote.sock");
    let process = start(
        dir.path(),
        &socket,
        FileDriver::new(&dir.path().join("dev"), 1),
        7,
    )
    .await;
    let mut client = Client::connect(&socket).await;
    client.send(request::Request::Watch(wire::Watch {})).await;
    for _ in 0..3 {
        assert!(matches!(
            client.answer().await,
            Some(answer::Answer::Beat(_))
        ));
    }
    drop(client);
    process.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_mixed_version_rule_holds() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("remote.sock");
    let process = start(
        dir.path(),
        &socket,
        FileDriver::new(&dir.path().join("dev"), 1),
        7,
    )
    .await;

    let mut client = Client::connect(&socket).await;
    client
        .send_raw(&wire::Request {
            version: Some(wire::Version { major: 2, minor: 0 }),
            request: Some(request::Request::Hello(wire::Hello {})),
        })
        .await;
    let Some(answer::Answer::Refused(refused)) = client.answer().await else {
        panic!("another major is refused");
    };
    assert!(!refused.retryable);

    let mut client = Client::connect(&socket).await;
    let mut later = wire::Request {
        version: Some(wire::Version { major: 1, minor: 4 }),
        request: None,
    }
    .encode_to_vec();
    later.extend_from_slice(&[0x9a, 0x06, 0x00]);
    agentrun_remote::channel::frames::write_all(
        &client.stream,
        &(later.len() as u32).to_be_bytes(),
    )
    .await
    .unwrap();
    agentrun_remote::channel::frames::write_all(&client.stream, &later)
        .await
        .unwrap();
    assert!(matches!(
        client.answer().await,
        Some(answer::Answer::Unsupported(_))
    ));
    process.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_hands_over_its_device_and_wakes_on_each_record() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("remote.sock");
    let driver = FileDriver::new(&dir.path().join("dev"), 40);
    let process = start(dir.path(), &socket, std::sync::Arc::clone(&driver), 7).await;

    let mut backing = Client::connect(&socket).await;
    let spec = serde_json::to_vec(&root_spec(dir.path(), 3, "control-1")).unwrap();
    backing
        .send(request::Request::OpenRootfs(wire::OpenRootfs { spec }))
        .await;
    let Some(answer::Answer::OpenedRootfs(opened)) = backing.answer().await else {
        panic!("an opened root");
    };
    assert_eq!(opened.pid, 7);
    let descriptor = backing
        .reader
        .take_descriptor()
        .expect("an opened root carries its device's descriptor");
    let mut device = String::new();
    std::fs::File::from(descriptor)
        .read_to_string(&mut device)
        .unwrap();
    assert_eq!(device, "the bytes of device 40");

    let vmm = wire::BackingMessage {
        version: Some(wire::Version { major: 1, minor: 0 }),
        message: Some(backing_message::Message::ExpectedVmm(wire::ExpectedVmm {
            pid: 4242,
            start_time: 9,
            uid: 1000,
        })),
    };
    backing.send_raw(&vmm).await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), backing.handoff_byte())
            .await
            .unwrap(),
        Some(1),
        "a published record writes one byte"
    );
    assert_eq!(driver.log.lock().vmms[0].pid, 4242);

    let answer::Answer::Listed(listed) = ask(&socket, request::Request::List(wire::List {})).await
    else {
        panic!("a list");
    };
    assert_eq!(listed.backings.len(), 1);
    assert_eq!(listed.backings[0].backing, opened.backing);
    assert_eq!(listed.backings[0].incarnation, "control-1");
    assert!(!listed.backings[0].ended);

    let close = request::Request::Close(wire::Close {
        kind: wire::BackingKind::Rootfs as i32,
        sandbox: sandbox().to_string(),
        execution: 3,
        backing: Some(opened.backing),
    });
    assert!(matches!(
        ask(&socket, close).await,
        answer::Answer::Closed(_)
    ));
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), backing.handoff_byte())
            .await
            .unwrap(),
        None,
        "the connection closing is the first sign the backing ended"
    );
    assert_eq!(driver.log.lock().closed, vec![40]);
    process.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_memory_open_answers_its_owner_and_the_control_side_closing_ends_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("remote.sock");
    let driver = FileDriver::new(&dir.path().join("dev"), 60);
    let process = start(dir.path(), &socket, std::sync::Arc::clone(&driver), 7).await;
    let spec = serde_json::to_vec(&memory_spec(dir.path(), 5, "control-1")).unwrap();
    let mut backing = Client::connect(&socket).await;
    backing
        .send(request::Request::OpenMemory(wire::OpenMemory {
            spec: spec.clone(),
        }))
        .await;
    let Some(answer::Answer::Opened(owner)) = backing.answer().await else {
        panic!("an opened memory backing");
    };
    let owner: MemoryBackingOwner = serde_json::from_slice(&owner.json).unwrap();
    assert_eq!(owner.pid, 7);
    assert!(
        backing.reader.take_descriptor().is_none(),
        "an opened memory backing carries none"
    );
    drop(backing);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let refused = ask(
        &socket,
        request::Request::OpenMemory(wire::OpenMemory { spec }),
    )
    .await;
    let answer::Answer::Refused(refused) = refused else {
        panic!("the same incarnation's second open is refused");
    };
    assert!(!refused.retryable);
    let flush = request::Request::FlushMemory(wire::FlushMemory {
        sandbox: sandbox().to_string(),
        execution: 5,
        kind: wire::BackingKind::Memory as i32,
    });
    assert!(matches!(
        ask(&socket, flush).await,
        answer::Answer::Flushed(_)
    ));
    process.stop().await;
    assert_eq!(
        driver.log.lock().left,
        vec![60],
        "a stop leaves the device for the next process"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn background_work_answers_accepted_then_its_outcome() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("remote.sock");
    let process = start(
        dir.path(),
        &socket,
        FileDriver::new(&dir.path().join("dev"), 1),
        7,
    )
    .await;
    let job = serde_json::json!({
        "version": {"major": 1, "minor": 0},
        "key": "memory-flat",
        "manifest": "{}",
        "source": "origin",
        "tenant_id": "t0a1b2c3",
        "grants": [],
        "roots": [dir.path().join("store")],
        "output": dir.path().join("flat.img"),
    });
    let mut client = Client::connect(&socket).await;
    client
        .send(request::Request::Flatten(wire::Flatten {
            job: serde_json::to_vec(&job).unwrap(),
        }))
        .await;
    assert!(matches!(
        client.answer().await,
        Some(answer::Answer::Accepted(_))
    ));
    let Some(answer::Answer::Flattened(outcome)) = client.answer().await else {
        panic!("a flatten's outcome");
    };
    let outcome: serde_json::Value = serde_json::from_slice(&outcome.json).unwrap();
    assert_eq!(outcome["key"], "memory-flat");
    assert_eq!(outcome["end"], "failed");
    process.stop().await;
}
