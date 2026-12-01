use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::Duration;

use agentrun_guest_wire::agent::v1::{GuestEnvelope, guest_envelope};
use bytes::Bytes;
use prost::Message;
use tokio::io::AsyncReadExt;

use super::*;
use agentrun_guest_wire::GuestFrame;
use agentrun_guest_wire::operations::OutputStream;

use crate::frames::execution_output;

fn sizes() -> LaneSizes {
    LaneSizes {
        control_frames: 2,
        data_slots: 4,
        data_bytes: 1024,
        file_slots: 4,
        file_bytes: 1024,
    }
}

async fn read_frame(reader: &mut tokio::io::DuplexStream) -> GuestEnvelope {
    let mut header = [0u8; 4];
    reader.read_exact(&mut header).await.unwrap();
    let mut payload = vec![0u8; u32::from_be_bytes(header) as usize];
    reader.read_exact(&mut payload).await.unwrap();
    GuestEnvelope::decode(&payload[..]).unwrap()
}

fn control_op(envelope: &GuestEnvelope) -> String {
    match &envelope.payload {
        Some(guest_envelope::Payload::ControlJson(json)) => {
            let value: serde_json::Value = serde_json::from_slice(json).unwrap();
            value["op"].as_str().unwrap().to_string()
        }
        other => format!("{other:?}"),
    }
}

#[tokio::test]
async fn the_control_lane_goes_first_and_a_split_frame_is_one_frame() {
    let (control, outbox, parts) = lanes(sizes());
    let (agent_side, mut host) = tokio::io::duplex(64 * 1024);
    let data = execution_output(1, OutputStream::Stdout, 0, Bytes::from_static(b"out")).unwrap();
    outbox.send_data(Frame::Split(data)).await.unwrap();
    control
        .send(&GuestFrame::Keepalive(Default::default()))
        .unwrap();
    let writer = tokio::spawn(run(
        agent_side,
        parts,
        Arc::new(AtomicBool::new(false)),
        Duration::from_secs(60),
    ));
    assert_eq!(control_op(&read_frame(&mut host).await), "keepalive");
    let output = read_frame(&mut host).await;
    match output.payload {
        Some(guest_envelope::Payload::ExecutionOutput(output)) => {
            assert_eq!(&output.data[..], b"out")
        }
        other => panic!("{other:?}"),
    }
    assert!(!outbox.is_closed());
    let waiting = outbox.clone();
    let closed = tokio::spawn(async move { waiting.closed().await });
    drop(control);
    writer.await.unwrap().unwrap();
    assert!(outbox.is_closed());
    tokio::time::timeout(Duration::from_secs(5), closed)
        .await
        .unwrap()
        .unwrap();
    assert!(outbox.send_data(Frame::Whole(vec![1])).await.is_err());
}

#[tokio::test]
async fn a_full_control_lane_means_the_peer_stopped_reading() {
    let (control, _outbox, _parts) = lanes(sizes());
    let frame = GuestFrame::Keepalive(Default::default());
    control.send(&frame).unwrap();
    control.send(&frame).unwrap();
    assert!(matches!(
        control.send(&frame),
        Err(crate::error::Error::ControlLaneFull { .. })
    ));
}

#[tokio::test]
async fn credit_marks_carry_the_latest_credit_once() {
    let (control, outbox, parts) = lanes(sizes());
    let credit = Arc::new(AtomicU64::new(10));
    outbox.mark_credit(7, &credit);
    credit.store(20, std::sync::atomic::Ordering::Release);
    outbox.mark_credit(7, &credit);
    let (agent_side, mut host) = tokio::io::duplex(64 * 1024);
    let writer = tokio::spawn(run(
        agent_side,
        parts,
        Arc::new(AtomicBool::new(false)),
        Duration::from_secs(60),
    ));
    let frame = read_frame(&mut host).await;
    match frame.payload {
        Some(guest_envelope::Payload::FileCredit(credit)) => {
            assert_eq!((credit.transfer_id, credit.up_to), (7, 20))
        }
        other => panic!("{other:?}"),
    }
    // The second mark made no second frame.
    control
        .send(&GuestFrame::Keepalive(Default::default()))
        .unwrap();
    assert_eq!(control_op(&read_frame(&mut host).await), "keepalive");
    drop(control);
    writer.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_keepalive_follows_silence_once_enabled() {
    let (control, _outbox, parts) = lanes(sizes());
    let (agent_side, mut host) = tokio::io::duplex(64 * 1024);
    let enabled = Arc::new(AtomicBool::new(true));
    let writer = tokio::spawn(run(agent_side, parts, enabled, Duration::from_millis(20)));
    assert_eq!(control_op(&read_frame(&mut host).await), "keepalive");
    assert_eq!(control_op(&read_frame(&mut host).await), "keepalive");
    drop(control);
    writer.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_producer_waits_for_room_on_its_lane() {
    let (control, outbox, parts) = lanes(LaneSizes {
        data_bytes: 8,
        ..sizes()
    });
    outbox.send_data(Frame::Whole(vec![0; 8])).await.unwrap();
    // The lane's bytes are taken until the writer writes the first frame.
    let second = tokio::time::timeout(
        Duration::from_millis(50),
        outbox.send_data(Frame::Whole(vec![0; 8])),
    )
    .await;
    assert!(second.is_err());
    let (agent_side, mut host) = tokio::io::duplex(64 * 1024);
    let writer = tokio::spawn(run(
        agent_side,
        parts,
        Arc::new(AtomicBool::new(false)),
        Duration::from_secs(60),
    ));
    let mut first = [0u8; 8];
    host.read_exact(&mut first).await.unwrap();
    outbox.send_data(Frame::Whole(vec![1; 8])).await.unwrap();
    let mut second = [0u8; 8];
    host.read_exact(&mut second).await.unwrap();
    assert_eq!(second, [1; 8]);
    // The file lane has its own budget.
    outbox.send_file(Frame::Whole(vec![2; 4])).await.unwrap();
    let mut file = [0u8; 4];
    host.read_exact(&mut file).await.unwrap();
    assert_eq!(file, [2; 4]);
    drop(control);
    writer.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_failed_write_ends_the_writer() {
    let (_control, outbox, parts) = lanes(sizes());
    let (agent_side, host) = tokio::io::duplex(16);
    drop(host);
    let writer = tokio::spawn(run(
        agent_side,
        parts,
        Arc::new(AtomicBool::new(false)),
        Duration::from_secs(60),
    ));
    outbox.send_data(Frame::Whole(vec![0; 32])).await.unwrap();
    assert!(writer.await.unwrap().is_err());
    assert!(outbox.is_closed());
}
