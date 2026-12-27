use std::io::IoSlice;
use std::os::fd::{AsFd, AsRawFd};

use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};

use agentrun_node_channel::net::session::SessionEnd;

use super::*;
use crate::admission::tests::admit;

fn frame(message: wire::to_net::Message) -> Vec<u8> {
    encode_frame(&wire::ToNet {
        version: Some(ContractVersion::NET.into()),
        message: Some(message),
    })
    .unwrap()
}

/// Sends `bytes` with `descriptors` attached to their first byte.
fn send_with(
    stream: &std::os::unix::net::UnixStream,
    bytes: &[u8],
    descriptors: &[&std::fs::File],
) {
    let borrowed: Vec<_> = descriptors.iter().map(|file| file.as_fd()).collect();
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(8))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !borrowed.is_empty() {
        assert!(control.push(SendAncillaryMessage::ScmRights(&borrowed)));
    }
    let sent = sendmsg(
        stream,
        &[IoSlice::new(bytes)],
        &mut control,
        SendFlags::empty(),
    )
    .unwrap();
    assert_eq!(sent, bytes.len());
}

fn pair() -> (std::os::unix::net::UnixStream, UnixStream) {
    let (ours, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
    theirs.set_nonblocking(true).unwrap();
    (ours, UnixStream::from_std(theirs).unwrap())
}

#[tokio::test]
async fn descriptors_pair_with_their_frames_by_order() {
    let (control, worker) = pair();
    let files: Vec<std::fs::File> = (0..2).map(|_| tempfile::tempfile().unwrap()).collect();
    // A plain frame, then two descriptor-carrying frames sent in one write with both
    // descriptors on its first byte.
    let mut bytes = frame(wire::to_net::Message::State(wire::State::default()));
    send_with(&control, &bytes, &[]);
    bytes = frame(wire::to_net::Message::Admit(admit(1)));
    bytes.extend_from_slice(&frame(wire::to_net::Message::ExportImage(
        wire::ExportImage {
            digest: vec![1; 32],
            length: 1,
        },
    )));
    send_with(&control, &bytes, &[&files[0], &files[1]]);

    let mut reader = FrameReader::default();
    let mut session = ServerSession::new();
    let first = reader.read(&worker, &mut session).await.unwrap();
    assert!(matches!(first, Delivery::State(_)));
    for _ in 0..2 {
        let queued = reader.read(&worker, &mut session).await.unwrap();
        assert!(matches!(queued, Delivery::Queued));
    }
    let second = session.next_ordered().unwrap();
    assert!(matches!(second.message, wire::to_net::Message::Admit(_)));
    let third = session.next_ordered().unwrap();
    assert!(matches!(
        third.message,
        wire::to_net::Message::ExportImage(_)
    ));
    let (hub, image) = (second.descriptor.unwrap(), third.descriptor.unwrap());
    let inode = |fd: &OwnedFd| rustix::fs::fstat(fd).unwrap().st_ino;
    let file_inode = |file: &std::fs::File| rustix::fs::fstat(file).unwrap().st_ino;
    assert_eq!(inode(&hub), file_inode(&files[0]));
    assert_eq!(inode(&image), file_inode(&files[1]));
    assert_ne!(hub.as_raw_fd(), image.as_raw_fd());
}

#[tokio::test]
async fn a_descriptor_frame_without_its_descriptor_breaks_the_rule() {
    let (control, worker) = pair();
    let mut bytes = frame(wire::to_net::Message::State(wire::State::default()));
    bytes.extend_from_slice(&frame(wire::to_net::Message::Admit(admit(1))));
    send_with(&control, &bytes, &[]);
    let mut reader = FrameReader::default();
    let mut session = ServerSession::new();
    let state = reader.read(&worker, &mut session).await.unwrap();
    assert!(matches!(state, Delivery::State(_)));
    let admit = reader.read(&worker, &mut session).await.unwrap();
    assert!(
        matches!(admit, Delivery::End(SessionEnd::Refused(_))),
        "{admit:?}"
    );
}

#[tokio::test]
async fn too_many_unclaimed_descriptors_end_the_connection() {
    let (control, worker) = pair();
    let files: Vec<std::fs::File> = (0..4).map(|_| tempfile::tempfile().unwrap()).collect();
    let refs: Vec<&std::fs::File> = files.iter().collect();
    let retire = frame(wire::to_net::Message::Retire(wire::Retire { key: None }));
    for _ in 0..5 {
        send_with(&control, &retire, &refs);
    }
    let mut reader = FrameReader::default();
    let mut session = ServerSession::new();
    let mut ended = false;
    for _ in 0..5 {
        if reader.read(&worker, &mut session).await.is_err() {
            ended = true;
            break;
        }
    }
    assert!(ended, "{} unclaimed", reader.unclaimed());
}

#[tokio::test]
async fn an_unknown_change_or_another_major_ends_the_connection() {
    let (control, worker) = pair();
    let unknown = encode_frame(&wire::ToNet {
        version: Some(ContractVersion::NET.into()),
        message: None,
    })
    .unwrap();
    send_with(&control, &unknown, &[]);
    let delivery = FrameReader::default()
        .read(&worker, &mut ServerSession::new())
        .await
        .unwrap();
    assert!(matches!(delivery, Delivery::End(SessionEnd::Unknown)));

    let (control, worker) = pair();
    let other = encode_frame(&wire::ToNet {
        version: Some(wire::Version { major: 9, minor: 0 }),
        message: Some(wire::to_net::Message::Inspect(wire::Inspect {})),
    })
    .unwrap();
    send_with(&control, &other, &[]);
    let delivery = FrameReader::default()
        .read(&worker, &mut ServerSession::new())
        .await
        .unwrap();
    assert!(matches!(
        delivery,
        Delivery::End(SessionEnd::OtherMajor { peer: 9 })
    ));
}

/// A worker that binds nothing.
fn idle_worker() -> Worker<impl Binder> {
    struct Nothing;
    impl Binder for Nothing {
        fn bind(
            &self,
            _hub: Option<OwnedFd>,
            _jail: Option<&wire::NamespaceIdentity>,
            _admission: &std::sync::Arc<crate::Admission>,
        ) -> std::result::Result<crate::Bound, String> {
            Ok(Box::new(()))
        }
    }
    Worker::new(
        crate::WorkerSettings::default(),
        crate::WorkerIdentity {
            id: vec![1; 16],
            version: "v".repeat(64),
            pid: 42,
            start_time: 7,
            started_at: 1,
        },
        std::sync::Arc::new(crate::Denials::of_lists("", "").unwrap()),
        Nothing,
    )
}

/// What the worker says next, and how long it took to.
async fn said(control: &mut UnixStream) -> (wire::from_net::Message, Duration) {
    use prost::Message as _;
    use tokio::io::AsyncReadExt as _;
    let began = std::time::Instant::now();
    let mut header = [0u8; FRAME_HEADER_BYTES];
    control.read_exact(&mut header).await.unwrap();
    let mut body = vec![0u8; frame_length(header).unwrap()];
    control.read_exact(&mut body).await.unwrap();
    let message = wire::FromNet::decode(body.as_slice()).unwrap().message;
    (message.unwrap(), began.elapsed())
}

#[tokio::test]
async fn a_served_connection_beats_from_its_first_state_on() {
    let (control, theirs) = pair();
    let serving = tokio::spawn(async move {
        let mut worker = idle_worker();
        serve_management(theirs, &mut worker, None, || 0).await
    });
    control.set_nonblocking(true).unwrap();
    let mut control = UnixStream::from_std(control).unwrap();
    // Nothing is said before the control process stated anything.
    let early = tokio::time::timeout(Duration::from_millis(100), said(&mut control)).await;
    assert!(early.is_err(), "{early:?}");
    let state = frame(wire::to_net::Message::State(wire::State::default()));
    // A frame that comes in two parts, a beat between them, is one frame.
    let (head, tail) = state.split_at(state.len() / 2);
    use tokio::io::AsyncWriteExt as _;
    control.write_all(head).await.unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    control.write_all(tail).await.unwrap();
    let mut beats = Vec::new();
    while beats.len() < 2 {
        if let (wire::from_net::Message::Beat(beat), waited) = said(&mut control).await {
            assert_eq!(beat.status.unwrap().pid, 42);
            beats.push(waited);
        }
    }
    assert!(beats[0] < BEAT_EVERY / 2, "the first at once: {beats:?}");
    assert!(beats[1] > BEAT_EVERY / 2, "{beats:?}");
    drop(control);
    serving.await.unwrap().unwrap_err();
}

#[tokio::test]
async fn a_retirement_is_confirmed_when_it_is_over_and_holds_nothing_up() {
    let (control, theirs) = pair();
    let mut worker = idle_worker();
    let hub = tempfile::tempfile().unwrap();
    worker.apply(wire::to_net::Message::Admit(admit(3)), Some(hub.into()), 0);
    let key = crate::AdmissionKey {
        epoch: "e1".into(),
        mark: 3,
    };
    let tasks = worker.admission(&key).unwrap().tasks.clone();
    let (end, ended) = tokio::sync::oneshot::channel::<()>();
    tasks.spawn(ended);
    let serving =
        tokio::spawn(async move { serve_management(theirs, &mut worker, None, || 0).await });
    control.set_nonblocking(true).unwrap();
    let mut control = UnixStream::from_std(control).unwrap();
    use tokio::io::AsyncWriteExt as _;
    // Not among the permitted ones, and stated as retiring.
    let state = wire::to_net::Message::State(wire::State {
        retiring: vec![key.to_wire()],
        ..Default::default()
    });
    control.write_all(&frame(state)).await.unwrap();
    let usage = wire::to_net::Message::Usage(wire::UsageAsk {
        ask: 9,
        ..Default::default()
    });
    control.write_all(&frame(usage)).await.unwrap();
    loop {
        match said(&mut control).await.0 {
            wire::from_net::Message::Usage(answer) => break assert_eq!(answer.ask, 9),
            wire::from_net::Message::Beat(_) => {}
            other => panic!("{other:?}"),
        }
    }
    end.send(()).unwrap();
    loop {
        match said(&mut control).await.0 {
            wire::from_net::Message::Retired(retired) => {
                break assert_eq!(retired.key, Some(key.to_wire()));
            }
            wire::from_net::Message::Beat(_) => {}
            other => panic!("{other:?}"),
        }
    }
    drop(control);
    serving.await.unwrap().unwrap_err();
}
