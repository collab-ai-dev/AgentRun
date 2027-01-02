//! The agent link over a Unix socket that speaks hybrid vsock: the dial and the readiness
//! wait, the reconnect after a restore with its seed, a port forward and the byte relay.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_agent_link::{
    AgentLink, ByteRelay, Error, LinkConfig, SessionError, Unready, VsockTarget,
};
use agentrun_guest_wire::operations::RootfsTransport;
use agentrun_guest_wire::transport::MANAGEMENT_PORT;
use agentrun_guest_wire::{
    ForwardPrelude, ForwardRefusal, GuestWireVersion, Hello, IdempotencyKey, LowerExpectation,
    ReadyExpectation, RestoreSeed, RootExpectation,
};
use support::{Agent, Vmm};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::Instant;

fn link(vmm: &Vmm) -> AgentLink {
    AgentLink::new(
        VsockTarget::Hybrid {
            socket: vmm.socket.clone(),
        },
        MANAGEMENT_PORT,
        LinkConfig::default(),
    )
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

#[tokio::test]
async fn the_readiness_wait_retries_until_the_agent_answers() {
    let dir = tempfile::tempdir().unwrap();
    let vmm = Vmm::start(dir.path(), Arc::new(Agent::default()));
    vmm.refuse_first.store(3, Ordering::SeqCst);
    let connected = link(&vmm)
        .wait_ready(&Hello::fresh(), soon())
        .await
        .unwrap();
    assert_eq!(connected.attempts, 4);
    assert_eq!(connected.session.wire(), GuestWireVersion::CURRENT);
    connected
        .session
        .probe(IdempotencyKey::try_from("p").unwrap(), soon())
        .await
        .unwrap();
}

#[tokio::test]
async fn a_guest_that_never_answers_is_inconclusive_and_one_that_answers_wrong_disqualified() {
    let dir = tempfile::tempdir().unwrap();
    let vmm = Vmm::start(dir.path(), Arc::new(Agent::default()));
    vmm.refuse_first.store(u32::MAX, Ordering::SeqCst);
    let error = link(&vmm)
        .wait_ready(&Hello::fresh(), Instant::now() + Duration::from_millis(50))
        .await
        .unwrap_err();
    let connects = vmm.connects.load(Ordering::SeqCst);
    assert!(connects > 2);
    let Error::Inconclusive {
        attempts, accepted, ..
    } = &error
    else {
        panic!("{error:?}");
    };
    // The wait may end while the VMM has yet to take its last connection.
    assert!(
        (connects..=connects + 1).contains(attempts),
        "{attempts} attempts, {connects} connections"
    );
    assert_eq!(*accepted, 0);
    assert_eq!(error.unready(), Unready::VmmRefused);
    assert!(error.to_string().contains("did not open guest port 1026"));

    let dir = tempfile::tempdir().unwrap();
    let agent = Arc::new(Agent::default());
    *agent.wire.lock() = GuestWireVersion { major: 2, minor: 0 };
    let vmm = Vmm::start(dir.path(), agent);
    let error = link(&vmm)
        .wait_ready(&Hello::fresh(), soon())
        .await
        .unwrap_err();
    assert!(
        matches!(
            error,
            Error::Session {
                source: SessionError::WireMismatch { .. },
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(
        vmm.connects.load(Ordering::SeqCst),
        1,
        "no retry after an answer"
    );
}

#[tokio::test]
async fn a_guest_that_takes_connections_and_is_silent_is_told_from_one_that_takes_none() {
    let dir = tempfile::tempdir().unwrap();
    let agent = Arc::new(Agent::default());
    agent.silent.store(true, Ordering::SeqCst);
    let vmm = Vmm::start(dir.path(), agent);
    let config = LinkConfig {
        attempt_timeout: Duration::from_millis(150),
        ..LinkConfig::default()
    };
    let target = VsockTarget::Hybrid {
        socket: vmm.socket.clone(),
    };
    let error = AgentLink::new(target, MANAGEMENT_PORT, config)
        .wait_ready(&Hello::fresh(), Instant::now() + Duration::from_millis(600))
        .await
        .unwrap_err();
    let Error::Inconclusive {
        attempts, accepted, ..
    } = &error
    else {
        panic!("{error:?}");
    };
    assert!((2..=5).contains(accepted), "{accepted}");
    assert!(accepted <= attempts);
    assert_eq!(error.unready(), Unready::Silent);
    assert!(error.to_string().contains("the handshake"), "{error}");
}

#[tokio::test]
async fn one_broken_connection_is_tried_again_and_two_in_a_row_are_an_answer() {
    let dir = tempfile::tempdir().unwrap();
    let agent = Arc::new(Agent::default());
    agent.garbled.store(1, Ordering::SeqCst);
    let vmm = Vmm::start(dir.path(), Arc::clone(&agent));
    let connected = link(&vmm)
        .wait_ready(&Hello::fresh(), soon())
        .await
        .unwrap();
    assert_eq!((connected.attempts, connected.accepted), (2, 2));
    agent.garbled.store(2, Ordering::SeqCst);
    let error = link(&vmm)
        .wait_ready(&Hello::fresh(), soon())
        .await
        .unwrap_err();
    assert!(matches!(error, Error::BrokenWire { .. }), "{error:?}");
    assert!(error.disqualifies());
    assert_eq!(error.unready(), Unready::Wire);
    assert_eq!(vmm.connects.load(Ordering::SeqCst), 4);
}

/// What a guest on a writable block root `vda` with no lower shows.
fn block_guest() -> ReadyExpectation {
    ReadyExpectation {
        root: Some(RootExpectation {
            transport: RootfsTransport::Block,
            device: Some("vda".into()),
            volume: None,
            writable: Some(true),
            dax: false,
            lower: LowerExpectation::Absent,
        }),
        generation_device: true,
        restored: None,
    }
}

#[tokio::test]
async fn a_guest_that_shows_its_specification_is_ready() {
    let dir = tempfile::tempdir().unwrap();
    let vmm = Vmm::start(dir.path(), Arc::new(Agent::default()));
    let connected = link(&vmm)
        .expecting(block_guest())
        .wait_ready(&Hello::fresh(), soon())
        .await
        .unwrap();
    assert_eq!(connected.session.ready().rootfs.device, "vda");
}

#[tokio::test]
async fn a_guest_whose_root_differs_from_its_specification_is_refused_naming_the_field() {
    let dir = tempfile::tempdir().unwrap();
    let agent = Arc::new(Agent::default());
    agent.rootfs.lock().device = "vdb".into();
    let vmm = Vmm::start(dir.path(), agent);
    let error = link(&vmm)
        .expecting(block_guest())
        .wait_ready(&Hello::fresh(), soon())
        .await
        .unwrap_err();
    assert!(matches!(error, Error::NotAsSpecified { .. }), "{error:?}");
    assert!(error.to_string().contains("device is vdb"), "{error}");
    assert!(error.disqualifies());
    assert_eq!(
        vmm.connects.load(Ordering::SeqCst),
        1,
        "an answer is not retried"
    );
    // Held to nothing, the same guest is ready.
    link(&vmm)
        .wait_ready(&Hello::fresh(), soon())
        .await
        .unwrap();
}

#[tokio::test]
async fn a_guest_without_a_generation_device_is_refused_on_a_boot_and_on_a_restore() {
    let dir = tempfile::tempdir().unwrap();
    let agent = Arc::new(Agent::default());
    *agent.generation_device.lock() = None;
    let vmm = Vmm::start(dir.path(), agent);
    let link = link(&vmm).expecting(block_guest());
    let error = link.wait_ready(&Hello::fresh(), soon()).await.unwrap_err();
    assert!(matches!(error, Error::NotAsSpecified { .. }), "{error:?}");
    assert!(
        error.to_string().contains("VM generation device"),
        "{error}"
    );
    let seed = RestoreSeed {
        machine_id: "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978".into(),
        wall_clock_unix_nanos: 1_767_225_600_000_000_000,
    };
    let error = link
        .reconnect_after_restore(seed, None, soon())
        .await
        .unwrap_err();
    assert!(matches!(error, Error::NotAsSpecified { .. }), "{error:?}");
}

#[tokio::test]
async fn a_missing_socket_is_a_guest_that_has_not_answered() {
    let dir = tempfile::tempdir().unwrap();
    let target = VsockTarget::hybrid_in(dir.path());
    let link = AgentLink::new(target, MANAGEMENT_PORT, LinkConfig::default());
    let error = link
        .wait_ready(&Hello::fresh(), Instant::now() + Duration::from_millis(20))
        .await
        .unwrap_err();
    let Error::Inconclusive {
        attempts, accepted, ..
    } = &error
    else {
        panic!("{error:?}");
    };
    assert!(*attempts >= 2, "{attempts}");
    assert_eq!(*accepted, 0);
    assert_eq!(error.unready(), Unready::NoSocket);
    let socket = dir.path().display().to_string();
    assert!(error.to_string().contains(&socket), "{error}");
}

#[tokio::test]
async fn a_restore_reconnects_with_its_seed_which_the_agent_takes_once() {
    let dir = tempfile::tempdir().unwrap();
    let agent = Arc::new(Agent::default());
    let vmm = Vmm::start(dir.path(), Arc::clone(&agent));
    let link = link(&vmm);
    let first = link.wait_ready(&Hello::fresh(), soon()).await.unwrap();
    // The snapshot's connections are gone after a restore.
    drop(first);
    let seed = RestoreSeed {
        machine_id: "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978".into(),
        wall_clock_unix_nanos: 1_767_225_600_000_000_000,
    };
    vmm.refuse_first.store(2, Ordering::SeqCst);
    let restored = link
        .reconnect_after_restore(seed.clone(), None, soon())
        .await
        .unwrap();
    assert_eq!(
        restored.session.ready().restored.as_deref(),
        Some(seed.machine_id.as_str())
    );
    // A hello retried on a fresh connection carries the same seed: taken once.
    let again = link
        .reconnect_after_restore(seed, None, soon())
        .await
        .unwrap();
    assert!(again.session.ready().restored.is_some());
    assert_eq!(agent.seeds_taken.load(Ordering::SeqCst), 1);
    assert_eq!(agent.hellos.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn a_forward_reaches_the_guest_port_or_names_its_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let vmm = Vmm::start(dir.path(), Arc::new(Agent::default()));
    let link = link(&vmm);
    let mut stream = link
        .forward(ForwardPrelude {
            port: 8080,
            wait_ms: None,
        })
        .await
        .unwrap();
    stream.write_all(b"ping").await.unwrap();
    stream.shutdown().await.unwrap();
    let mut echoed = Vec::new();
    stream.read_to_end(&mut echoed).await.unwrap();
    assert_eq!(echoed, b"ping");

    let error = link
        .forward(ForwardPrelude {
            port: 9,
            wait_ms: Some(10),
        })
        .await
        .unwrap_err();
    let Error::ForwardRefused { refusal, .. } = error else {
        panic!("{error:?}");
    };
    assert_eq!(refusal, ForwardRefusal::GuestPortRefused);
}

#[tokio::test]
async fn a_relay_copies_a_client_to_a_forward_both_ways() {
    let dir = tempfile::tempdir().unwrap();
    let vmm = Vmm::start(dir.path(), Arc::new(Agent::default()));
    let guest = link(&vmm)
        .forward(ForwardPrelude {
            port: 8080,
            wait_ms: None,
        })
        .await
        .unwrap();
    let (mut client, relay_side) = tokio::io::duplex(1024);
    let relay = tokio::spawn(async move { ByteRelay::default().run(relay_side, guest).await });
    client.write_all(b"through the relay").await.unwrap();
    client.shutdown().await.unwrap();
    let mut echoed = Vec::new();
    client.read_to_end(&mut echoed).await.unwrap();
    assert_eq!(echoed, b"through the relay");
    let end = relay.await.unwrap().unwrap();
    assert_eq!((end.forward, end.backward, end.idle), (17, 17, false));
}

#[cfg(not(target_os = "linux"))]
#[tokio::test]
async fn kernel_vsock_is_refused_off_linux() {
    let target = VsockTarget::Kernel { cid: 3 };
    let error = target.dial(1024, Duration::from_secs(1)).await.unwrap_err();
    assert!(matches!(error, Error::Unsupported { .. }), "{error:?}");
}
