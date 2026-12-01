//! A new remote process takes over the backings its predecessor left: it answers as recovering
//! while it takes each device back, reopens every backing from its records with the same IDs,
//! ends a backing whose device it cannot take back, and then serves.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use agentrun_node_channel::remote::v1::{self as wire, answer, request};
use agentrun_remote::BackingKind;
use agentrun_remote::records::backing::RootfsBackingOwner;
use agentrun_remote::records::{self, Loaded};
use support::{Client, FileDriver, ask, memory_spec, root_spec, sandbox, start};

async fn open_root(
    socket: &std::path::Path,
    system: &std::path::Path,
    execution: u64,
) -> (Client, u64) {
    let mut client = Client::connect(socket).await;
    let spec = serde_json::to_vec(&root_spec(system, execution, "control-1")).unwrap();
    client
        .send(request::Request::OpenRootfs(wire::OpenRootfs { spec }))
        .await;
    let Some(answer::Answer::OpenedRootfs(opened)) = client.answer().await else {
        panic!("an opened root");
    };
    (client, opened.backing)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_takes_over_its_predecessors_backings() {
    let dir = tempfile::tempdir().unwrap();
    let system = dir.path().join("system");
    let socket = dir.path().join("remote.sock");
    let driver = FileDriver::new(&dir.path().join("dev"), 100);

    let first = start(&system, &socket, Arc::clone(&driver), 11).await;
    let (handoff, root) = open_root(&socket, &system, 1).await;
    let (_lost_handoff, _) = open_root(&socket, &system, 2).await;
    let mut memory = Client::connect(&socket).await;
    memory
        .send(request::Request::OpenMemory(wire::OpenMemory {
            spec: serde_json::to_vec(&memory_spec(&system, 1, "control-1")).unwrap(),
        }))
        .await;
    assert!(matches!(
        memory.answer().await,
        Some(answer::Answer::Opened(_))
    ));
    // The process stops (or is killed): its devices stay started, its records stay.
    first.stop().await;
    drop((handoff, memory));
    assert_eq!(driver.log.lock().left.len(), 3);
    assert!(driver.log.lock().closed.is_empty());

    // The device of execution 2 cannot be taken back; every takeover waits on the gate.
    driver.lost.lock().push(101);
    driver.close_gate();
    let replacement = {
        let (system, socket, driver) = (system.clone(), socket.clone(), Arc::clone(&driver));
        tokio::spawn(async move { start(&system, &socket, driver, 12).await })
    };
    let mut recovering = false;
    for _ in 0..200 {
        if socket.exists()
            && tokio::net::UnixStream::connect(&socket).await.is_ok()
            && let answer::Answer::Hello(status) =
                ask(&socket, request::Request::Hello(wire::Hello {})).await
            && status.pid == 12
            && status.phase == wire::Phase::Recovering as i32
        {
            recovering = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        recovering,
        "the channel answers as recovering while devices are taken back"
    );
    let open = ask(
        &socket,
        request::Request::OpenRootfs(wire::OpenRootfs {
            spec: serde_json::to_vec(&root_spec(&system, 9, "control-1")).unwrap(),
        }),
    )
    .await;
    let answer::Answer::Refused(refused) = open else {
        panic!("an open while recovering is refused");
    };
    assert!(refused.retryable);
    driver.open_gate();
    let second = replacement.await.unwrap();

    let recovered = second.recovered();
    assert_eq!(recovered.reopened.len(), 2, "{recovered:?}");
    assert_eq!(
        recovered.reopened[0].kind,
        BackingKind::Memory,
        "memory devices first"
    );
    assert_eq!(recovered.ended.len(), 1);
    let resumed: Vec<Option<u32>> = driver
        .log
        .lock()
        .opened
        .iter()
        .skip(3)
        .map(|(_, device)| *device)
        .collect();
    assert!(
        resumed.contains(&Some(100)) && resumed.contains(&Some(102)),
        "{resumed:?}"
    );

    let answer::Answer::Hello(status) = ask(&socket, request::Request::Hello(wire::Hello {})).await
    else {
        panic!("a status");
    };
    assert_eq!(status.phase, wire::Phase::Serving as i32);
    assert_eq!(status.backings, 2);
    let answer::Answer::Listed(listed) = ask(&socket, request::Request::List(wire::List {})).await
    else {
        panic!("a list");
    };
    let root_summary = listed
        .backings
        .iter()
        .find(|b| b.kind == wire::BackingKind::Rootfs as i32 && b.execution == 1)
        .unwrap();
    assert_eq!(
        root_summary.backing, root,
        "a reopened backing keeps its ID"
    );
    assert!(!root_summary.ended);
    let lost = listed
        .backings
        .iter()
        .find(|b| b.kind == wire::BackingKind::Rootfs as i32 && b.execution == 2)
        .unwrap();
    assert!(
        lost.ended,
        "a backing whose device was not taken back ended"
    );

    let owner_dir = system
        .join("root-backings")
        .join(format!("{}-1", sandbox()));
    match records::load::<RootfsBackingOwner>(&owner_dir.join("owner.json")) {
        Loaded::Record(owner) => {
            assert_eq!(owner.pid, 12, "the owner names the serving process");
            assert_eq!(owner.device_id, 100);
        }
        other => panic!("{other:?}"),
    }
    let close = request::Request::Close(wire::Close {
        kind: wire::BackingKind::Rootfs as i32,
        sandbox: sandbox().to_string(),
        execution: 1,
        backing: None,
    });
    assert!(matches!(
        ask(&socket, close).await,
        answer::Answer::Closed(_)
    ));
    assert_eq!(driver.log.lock().closed, vec![100]);
    assert!(!owner_dir.exists());
    let close_lost = request::Request::Close(wire::Close {
        kind: wire::BackingKind::Rootfs as i32,
        sandbox: sandbox().to_string(),
        execution: 2,
        backing: None,
    });
    assert!(matches!(
        ask(&socket, close_lost).await,
        answer::Answer::Closed(_)
    ));
    second.stop().await;
}
