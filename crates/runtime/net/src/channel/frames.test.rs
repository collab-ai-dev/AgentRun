use std::fs::File;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;

use agentrun_node_channel::net::v1 as wire;
use prost::Message;

use super::*;

fn unroute(id: &str) -> wire::ToNet {
    wire::ToNet {
        version: Some(wire::Version { major: 1, minor: 0 }),
        message: Some(wire::to_net::Message::Unroute(wire::Unroute {
            sandbox_id: id.into(),
        })),
    }
}

fn admit() -> wire::ToNet {
    wire::ToNet {
        version: Some(wire::Version { major: 1, minor: 0 }),
        message: Some(wire::to_net::Message::Admit(wire::Admit::default())),
    }
}

#[test]
fn frames_and_their_descriptors_pair_by_order() {
    let (mut a, b) = UnixStream::pair().unwrap();
    let first = File::open("/dev/null").unwrap();
    let second = File::open("/dev/null").unwrap();
    send_frame(&mut a, &unroute("s1"), None).unwrap();
    send_frame(&mut a, &admit(), Some(first.as_fd())).unwrap();
    send_frame(&mut a, &unroute("s2"), None).unwrap();
    send_frame(&mut a, &admit(), Some(second.as_fd())).unwrap();
    drop(a);
    let mut reader = FrameReader::new();
    let mut kinds = Vec::new();
    let mut descriptors = 0;
    while let Some(frame) = reader.read_frame(&b).unwrap() {
        let message = wire::ToNet::decode(frame.as_slice()).unwrap();
        match message.message.unwrap() {
            wire::to_net::Message::Admit(_) => {
                kinds.push("admit");
                assert!(reader.take_descriptor().is_some());
                descriptors += 1;
            }
            wire::to_net::Message::Unroute(unroute) => kinds.push(if unroute.sandbox_id == "s1" {
                "s1"
            } else {
                "s2"
            }),
            _ => kinds.push("other"),
        }
    }
    assert_eq!(kinds, vec!["s1", "admit", "s2", "admit"]);
    assert_eq!(descriptors, 2);
    assert_eq!(reader.unclaimed(), 0);
}

#[test]
fn a_length_past_the_bound_is_refused_before_it_is_read() {
    let mut reader = FrameReader::new();
    reader.push(&(65u32 << 20).to_be_bytes(), []).unwrap();
    assert!(reader.next_frame().is_err());
    let mut partial = FrameReader::new();
    partial.push(&[0, 0, 0, 9, 1, 2], []).unwrap();
    assert_eq!(partial.next_frame().unwrap(), None);
}

#[test]
fn too_many_unclaimed_descriptors_end_the_connection() {
    let mut reader = FrameReader::new();
    let files: Vec<OwnedFd> = (0..=MAX_UNCLAIMED_DESCRIPTORS)
        .map(|_| OwnedFd::from(File::open("/dev/null").unwrap()))
        .collect();
    assert!(reader.push(&[], files).is_err());
}

#[test]
fn a_stream_that_ends_inside_a_frame_is_refused() {
    let (mut a, b) = UnixStream::pair().unwrap();
    a.write_all(&[0, 0, 0, 10, 1]).unwrap();
    drop(a);
    let mut reader = FrameReader::new();
    assert!(reader.read_frame(&b).is_err());
}

#[test]
fn a_peer_of_another_account_is_refused() {
    assert!(check_peer(990, 990).is_ok());
    assert!(matches!(
        check_peer(0, 990),
        Err(crate::error::NetError::PeerRefused { uid: 0, .. })
    ));
}

#[cfg(target_os = "linux")]
#[test]
fn the_peer_of_a_pair_is_this_process() {
    // SO_PEERCRED exists only on Linux.
    let (a, _b) = UnixStream::pair().unwrap();
    assert_eq!(peer_uid(&a).unwrap(), rustix::process::getuid().as_raw());
}
