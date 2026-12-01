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
    let served = ServedAdmissions::new();
    let mut session = ServerSession::new();
    let first = reader.read(&worker, &mut session, &served).await.unwrap();
    assert!(matches!(first, Delivery::State { .. }));
    for _ in 0..2 {
        let queued = reader.read(&worker, &mut session, &served).await.unwrap();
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
    let served = ServedAdmissions::new();
    let mut session = ServerSession::new();
    let state = reader.read(&worker, &mut session, &served).await.unwrap();
    assert!(matches!(state, Delivery::State { .. }));
    let admit = reader.read(&worker, &mut session, &served).await.unwrap();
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
    let served = ServedAdmissions::new();
    let mut session = ServerSession::new();
    let mut ended = false;
    for _ in 0..5 {
        if reader.read(&worker, &mut session, &served).await.is_err() {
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
    let served = ServedAdmissions::new();
    let delivery = FrameReader::default()
        .read(&worker, &mut ServerSession::new(), &served)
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
        .read(&worker, &mut ServerSession::new(), &served)
        .await
        .unwrap();
    assert!(matches!(
        delivery,
        Delivery::End(SessionEnd::OtherMajor { peer: 9 })
    ));
}
