use std::sync::Arc;

use agentrun_guest_wire::agent::v1::guest_envelope;
use agentrun_guest_wire::operations::{Hello, ServiceBootstrap};
use agentrun_guest_wire::{GuestFrame, decode_guest};

use super::*;
use crate::net::{CommandRunner, Outcome, Step};
use crate::service::ServiceSystem;

/// A system whose clock and commands do nothing.
struct Quiet;

impl CommandRunner for Quiet {
    fn run(&self, _step: &Step) -> std::io::Result<Outcome> {
        Ok(Outcome::default())
    }
}

impl ServiceSystem for Quiet {
    fn set_clock(&self, _unix_nanos: u64) -> std::io::Result<()> {
        Ok(())
    }

    fn mix_entropy(&self, _bytes: &[u8; 32]) -> std::io::Result<()> {
        Ok(())
    }

    fn runner(&self) -> &dyn CommandRunner {
        self
    }

    fn note(&self, _line: &str) {}
}

fn hello() -> Vec<u8> {
    encode_control(&HostFrame::Hello(Hello {
        wire: GuestWireVersion::CURRENT,
        restore: None,
        reclaim_min_age_ms: None,
        trim_free_lists_secs: None,
        idle_reclaim: None,
    }))
    .unwrap()
}

async fn bind(service: &Service) {
    service
        .bootstrap(ServiceBootstrap {
            instance_id: "vm".to_string(),
            network: None,
            adopt: false,
            sandbox_id: "sbx".to_string(),
            wall_clock_unix_nanos: 1,
        })
        .await
        .unwrap();
}

/// The control frames of `bytes`.
fn frames(mut bytes: &[u8]) -> Vec<GuestFrame> {
    let mut frames = Vec::new();
    while let Ok(Some((payload, used))) = agentrun_guest_wire::split_frame(bytes) {
        let envelope = decode_guest(bytes::Bytes::copy_from_slice(payload)).unwrap();
        match envelope.payload {
            Some(guest_envelope::Payload::ControlJson(json)) => {
                frames.push(serde_json_frame(&json));
            }
            other => panic!("not a control frame: {other:?}"),
        }
        bytes = &bytes[used..];
    }
    frames
}

fn serde_json_frame(json: &[u8]) -> GuestFrame {
    agentrun_guest_wire::decode_control_json(json).unwrap()
}

#[tokio::test]
async fn an_unbound_service_answers_the_handshake_with_an_error() {
    let service = Service::new(Arc::new(Quiet));
    let (mut host, guest) = tokio::io::duplex(1 << 16);
    host.write_all(&hello()).await.unwrap();
    assert!(admit(guest, &service, "agent 1").await.is_none());
    let mut answer = Vec::new();
    host.read_to_end(&mut answer).await.unwrap();
    let frames = frames(&answer);
    assert_eq!(frames.len(), 2);
    match &frames[0] {
        GuestFrame::HelloAck(ack) => {
            assert_eq!(ack.wire, GuestWireVersion::CURRENT);
            assert_eq!(ack.agent, "agent 1");
        }
        other => panic!("no hello_ack: {other:?}"),
    }
    match &frames[1] {
        GuestFrame::Error(error) => {
            assert_eq!(error.request_id, None);
            assert!(error.error.retryable);
        }
        other => panic!("no error: {other:?}"),
    }
}

#[tokio::test]
async fn a_frame_that_is_not_a_hello_is_answered_with_the_error_alone() {
    let service = Service::new(Arc::new(Quiet));
    let (mut host, guest) = tokio::io::duplex(1 << 16);
    host.write_all(&[0, 0, 0, 0]).await.unwrap();
    assert!(admit(guest, &service, "agent").await.is_none());
    let mut answer = Vec::new();
    host.read_to_end(&mut answer).await.unwrap();
    let frames = frames(&answer);
    assert_eq!(frames.len(), 1);
    assert!(matches!(frames[0], GuestFrame::Error(_)));
}

#[tokio::test]
async fn a_bound_service_passes_the_connection_on_whole() {
    let service = Service::new(Arc::new(Quiet));
    bind(&service).await;
    let (mut host, guest) = tokio::io::duplex(1 << 16);
    host.write_all(b"anything").await.unwrap();
    let mut passed = admit(guest, &service, "agent").await.unwrap();
    let mut read = [0u8; 8];
    passed.read_exact(&mut read).await.unwrap();
    assert_eq!(&read, b"anything");
}

#[tokio::test]
async fn the_bytes_the_gate_read_are_put_back_in_front() {
    let (mut host, guest) = tokio::io::duplex(64);
    host.write_all(b"rest").await.unwrap();
    host.shutdown().await.unwrap();
    let mut prefixed = Prefixed::new(b"first-".to_vec(), guest);
    let mut all = Vec::new();
    prefixed.read_to_end(&mut all).await.unwrap();
    assert_eq!(all, b"first-rest");
    prefixed.write_all(b"out").await.unwrap();
    let mut out = [0u8; 3];
    host.read_exact(&mut out).await.unwrap();
    assert_eq!(&out, b"out");
}

#[tokio::test(start_paused = true)]
async fn a_silent_connection_of_an_unbound_service_is_left_after_10_s() {
    let service = Service::new(Arc::new(Quiet));
    let started = tokio::time::Instant::now();
    let (_silent, guest) = tokio::io::duplex(1 << 16);
    assert!(admit(guest, &service, "agent").await.is_none());
    assert_eq!(started.elapsed(), FIRST_FRAME);
    // One that stops within its frame as well.
    let (mut host, guest) = tokio::io::duplex(1 << 16);
    host.write_all(&hello()[..9]).await.unwrap();
    assert!(admit(guest, &service, "agent").await.is_none());
    assert_eq!(started.elapsed(), FIRST_FRAME * 2);
}
