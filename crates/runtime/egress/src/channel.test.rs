use std::io::IoSlice;
use std::os::fd::{AsFd, AsRawFd};

use agentrun_network_policy::DenySet;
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

/// Binds nothing, once `open` lets it.
struct Gated {
    open: std::sync::Arc<tokio::sync::Semaphore>,
}

impl Binder for Gated {
    fn bind(
        &self,
        _hub: Option<OwnedFd>,
        _jail: Option<&wire::NamespaceIdentity>,
        _admission: &std::sync::Arc<crate::Admission>,
    ) -> crate::Binds {
        let open = std::sync::Arc::clone(&self.open);
        Box::pin(async move {
            open.acquire().await.unwrap().forget();
            Ok(Box::new(()) as crate::Bound)
        })
    }
}

/// A worker that binds nothing, and takes no time for it.
fn idle_worker() -> Worker<Gated> {
    gated_worker(&std::sync::Arc::new(tokio::sync::Semaphore::new(1_000)))
}

/// A worker that is through with an admission for each permit of `open`.
fn gated_worker(open: &std::sync::Arc<tokio::sync::Semaphore>) -> Worker<Gated> {
    Worker::new(
        crate::WorkerSettings::default(),
        crate::WorkerIdentity {
            id: vec![1; 16],
            version: "v".repeat(64),
            pid: 42,
            start_time: 7,
            started_at: 1,
        },
        std::sync::Arc::new(DenySet::of_lists("", "", &[]).unwrap()),
        Gated {
            open: std::sync::Arc::clone(open),
        },
    )
}

fn key(mark: u32) -> crate::AdmissionKey {
    crate::AdmissionKey {
        epoch: "e1".into(),
        mark,
    }
}

/// What the worker says next but for its beats.
async fn told(control: &mut UnixStream) -> wire::from_net::Message {
    loop {
        match said(control).await.0 {
            wire::from_net::Message::Beat(_) => {}
            other => return other,
        }
    }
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
    let opening = worker.apply(wire::to_net::Message::Admit(admit(3)), None, 0);
    let Some(Reply::Opens(opening)) = opening.into_iter().next() else {
        panic!("the admission opens");
    };
    worker.opened(opening.over().await);
    let key = key(3);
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
    match told(&mut control).await {
        wire::from_net::Message::Usage(answer) => assert_eq!(answer.ask, 9),
        other => panic!("{other:?}"),
    }
    end.send(()).unwrap();
    match told(&mut control).await {
        wire::from_net::Message::Retired(retired) => assert_eq!(retired.key, Some(key.to_wire())),
        other => panic!("{other:?}"),
    }
    drop(control);
    serving.await.unwrap().unwrap_err();
}

/// While an admission opens, the worker beats and answers; what changes an admission waits.
#[tokio::test]
async fn an_admission_that_opens_holds_up_the_changes_behind_it_and_nothing_else() {
    let (control, theirs) = pair();
    let open = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
    let mut worker = gated_worker(&open);
    let hub = tempfile::tempfile().unwrap();
    let retire = |mark| {
        frame(wire::to_net::Message::Retire(wire::Retire {
            key: Some(key(mark).to_wire()),
        }))
    };
    let state = wire::to_net::Message::State(wire::State::default());
    send_with(&control, &frame(state.clone()), &[]);
    let admission = frame(wire::to_net::Message::Admit(admit(1)));
    send_with(&control, &admission, &[&hub]);
    send_with(&control, &retire(1), &[]);
    let usage = wire::to_net::Message::Usage(wire::UsageAsk {
        ask: 9,
        ..Default::default()
    });
    send_with(&control, &frame(usage), &[]);
    let serving = tokio::spawn(async move {
        serve_management(theirs, &mut worker, None, || 0)
            .await
            .unwrap_err();
        worker
    });
    control.set_nonblocking(true).unwrap();
    let mut control = UnixStream::from_std(control).unwrap();
    match told(&mut control).await {
        wire::from_net::Message::Usage(answer) => assert_eq!(answer.ask, 9),
        other => panic!("{other:?}"),
    }
    let mut beats = 0;
    while beats < 2 {
        match said(&mut control).await.0 {
            wire::from_net::Message::Beat(_) => beats += 1,
            other => panic!("{other:?}"),
        }
    }
    open.add_permits(1);
    match told(&mut control).await {
        wire::from_net::Message::Admitted(admitted) => {
            assert_eq!(admitted.key, Some(key(1).to_wire()));
        }
        other => panic!("{other:?}"),
    }
    match told(&mut control).await {
        wire::from_net::Message::Retired(retired) => {
            assert_eq!(retired.key, Some(key(1).to_wire()));
        }
        other => panic!("{other:?}"),
    }
    drop(control);
    assert_eq!(serving.await.unwrap().served(), 0);
}

/// The control process may be gone before an admission has opened: the next one finds it served.
#[tokio::test]
async fn an_admission_that_opens_as_its_connection_ends_is_served() {
    let (control, theirs) = pair();
    let open = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
    let mut worker = gated_worker(&open);
    let hub = tempfile::tempfile().unwrap();
    let state = wire::to_net::Message::State(wire::State::default());
    send_with(&control, &frame(state), &[]);
    let admission = frame(wire::to_net::Message::Admit(admit(1)));
    send_with(&control, &admission, &[&hub]);
    let serving = tokio::spawn(async move {
        serve_management(theirs, &mut worker, None, || 0)
            .await
            .unwrap_err();
        worker
    });
    // Once its first beat came, the state is applied, and the admission is next.
    control.set_nonblocking(true).unwrap();
    let mut control = UnixStream::from_std(control).unwrap();
    assert!(matches!(
        said(&mut control).await.0,
        wire::from_net::Message::Beat(_)
    ));
    tokio::time::sleep(Duration::from_millis(50)).await;
    drop(control);
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(!serving.is_finished());
    open.add_permits(1);
    let worker = serving.await.unwrap();
    assert!(worker.admission(&key(1)).is_some());
}

/// A receive that cannot take every descriptor ends the connection: the frames behind the lost
/// one would be served each other's images.
#[tokio::test]
async fn a_lost_descriptor_ends_the_connection() {
    let (control, worker) = pair();
    let files: Vec<std::fs::File> = (0..DESCRIPTORS_PER_RECEIVE * 2)
        .map(|_| tempfile::tempfile().unwrap())
        .collect();
    let image = frame(wire::to_net::Message::ExportImage(wire::ExportImage {
        digest: vec![1; 32],
        length: 1,
    }));
    let bytes: Vec<u8> = (0..files.len()).flat_map(|_| image.clone()).collect();
    send_with(&control, &bytes, &files.iter().collect::<Vec<_>>());
    let mut reader = FrameReader::default();
    let mut session = ServerSession::new();
    let error = reader.read(&worker, &mut session).await.unwrap_err();
    let chain = format!("{error:?}");
    assert!(chain.contains("a descriptor was lost"), "{chain}");
}
