use std::sync::Arc;
use std::sync::atomic::AtomicBool;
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

/// A connection whose reader reads on.
fn open() -> watch::Receiver<Ending> {
    watch::Sender::new(Ending::Open).subscribe()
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
    let (control, outbox, parts) = lanes(sizes(), open());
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

#[tokio::test(start_paused = true)]
async fn the_reader_waits_for_a_peer_that_reads_late_and_leaves_one_that_does_not() {
    let (control, _outbox, mut parts) = lanes(sizes(), open());
    let frame = GuestFrame::Keepalive(Default::default());
    control.room().await.unwrap();
    for _ in 0..ANSWERS_MOST {
        control.send(&frame).unwrap();
    }
    assert!(matches!(
        control.send(&frame),
        Err(crate::error::Error::ControlLaneFull { .. })
    ));
    let began = Instant::now();
    assert!(control.room().await.is_err());
    assert_eq!(began.elapsed(), LANE_WAIT);
    // One that reads meanwhile has its room.
    let (room, ()) = tokio::join!(control.room(), async {
        tokio::time::sleep(LANE_WAIT / 2).await;
        for _ in 0..ANSWERS_MOST {
            parts.control.recv().await.unwrap();
        }
    });
    room.unwrap();
}

fn run_writer(
    transport: tokio::io::DuplexStream,
    parts: WriterParts,
) -> tokio::task::JoinHandle<std::io::Result<()>> {
    let silent = Arc::new(AtomicBool::new(false));
    tokio::spawn(run(transport, parts, silent, Duration::from_secs(60)))
}

fn credit_in(envelope: GuestEnvelope) -> (CreditOf, u64) {
    match envelope.payload {
        Some(guest_envelope::Payload::FileCredit(credit)) => {
            (CreditOf::Upload(credit.transfer_id), credit.up_to)
        }
        Some(guest_envelope::Payload::ExecutionCredit(credit)) => {
            (CreditOf::Execution(credit.execution_id), credit.up_to)
        }
        Some(guest_envelope::Payload::SessionCredit(credit)) => {
            (CreditOf::Session(credit.session_id), credit.up_to)
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_credit_is_told_after_its_answer_and_at_its_latest() {
    let (control, outbox, parts) = lanes(sizes(), open());
    let same = |of| Credit::new(of, 10);
    let [upload, execution, session] = [
        CreditOf::Upload(7),
        CreditOf::Execution(7),
        CreditOf::Session(7),
    ]
    .map(same);
    // They rise before the peer knows what they are for.
    for credit in [&upload, &execution, &session] {
        outbox.raise(credit, 20);
    }
    let answer = encode_guest(&GuestFrame::Keepalive(Default::default())).unwrap();
    for credit in [&upload, &execution] {
        let credit = Some(Arc::clone(credit));
        outbox.send_answer(answer.clone(), credit).await.unwrap();
    }
    outbox.raise(&upload, 30);
    let (agent_side, mut host) = tokio::io::duplex(64 * 1024);
    let writer = run_writer(agent_side, parts);
    let told = [(CreditOf::Upload(7), 30), (CreditOf::Execution(7), 20)];
    for expected in told {
        assert_eq!(control_op(&read_frame(&mut host).await), "keepalive");
        assert_eq!(credit_in(read_frame(&mut host).await), expected);
    }
    // A credit that did not rise is not told again, and one lower never.
    outbox.raise(&upload, 30);
    outbox.raise(&upload, 5);
    outbox.raise(&execution, 21);
    assert_eq!(
        credit_in(read_frame(&mut host).await),
        (CreditOf::Execution(7), 21)
    );
    // The third was never answered: no word of it.
    drop(control);
    writer.await.unwrap().unwrap();
    let mut rest = Vec::new();
    host.read_to_end(&mut rest).await.unwrap();
    assert!(rest.is_empty());
}

#[tokio::test]
async fn what_is_queued_goes_to_a_peer_that_ended_its_side_and_not_to_one_that_broke_the_wire() {
    for (ending, lengths) in [(Ending::HalfClosed, 3), (Ending::Broken, 1)] {
        let how = watch::Sender::new(Ending::Open);
        let (control, outbox, parts) = lanes(sizes(), how.subscribe());
        outbox.send_data(Frame::Whole(vec![2; 8])).await.unwrap();
        outbox.send_file(Frame::Whole(vec![3; 8])).await.unwrap();
        let frame = GuestFrame::Keepalive(Default::default());
        control.send(&frame).unwrap();
        how.send_replace(ending);
        drop(control);
        let (agent_side, mut host) = tokio::io::duplex(64 * 1024);
        run_writer(agent_side, parts).await.unwrap().unwrap();
        assert_eq!(control_op(&read_frame(&mut host).await), "keepalive");
        let mut rest = Vec::new();
        host.read_to_end(&mut rest).await.unwrap();
        assert_eq!(rest.len(), (lengths - 1) * 8, "{ending:?}");
        assert!(outbox.is_closed());
    }
}

#[tokio::test(start_paused = true)]
async fn a_peer_that_ended_its_side_and_reads_nothing_is_left() {
    let how = watch::Sender::new(Ending::Open);
    let (_control, outbox, parts) = lanes(sizes(), how.subscribe());
    let (agent_side, _host) = tokio::io::duplex(16);
    let writer = run_writer(agent_side, parts);
    outbox.send_data(Frame::Whole(vec![0; 64])).await.unwrap();
    // With both sides open it waits as long as the peer does.
    tokio::time::sleep(10 * LAST_WRITES).await;
    assert!(!writer.is_finished());
    how.send_replace(Ending::HalfClosed);
    let began = Instant::now();
    let error = writer.await.unwrap().unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(began.elapsed() >= LAST_WRITES);
}

#[tokio::test]
async fn a_place_gives_back_what_its_frame_does_not_take() {
    let (_control, outbox, _parts) = lanes(sizes(), open());
    let place = outbox.place_for(1024).await.unwrap();
    place.send(Frame::Whole(vec![0; 24]));
    // The lane has all of its bytes but those of the frame.
    let place = outbox.data.place(1000).await.unwrap();
    assert_eq!(outbox.data.bytes.available_permits(), 0);
    drop(place);
    assert_eq!(outbox.data.bytes.available_permits(), 1000);
}

#[tokio::test]
async fn a_keepalive_follows_silence_once_enabled() {
    let (control, _outbox, parts) = lanes(sizes(), open());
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
    let narrow = LaneSizes {
        data_bytes: 8,
        ..sizes()
    };
    let (control, outbox, parts) = lanes(narrow, open());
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
    let (_control, outbox, parts) = lanes(sizes(), open());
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
