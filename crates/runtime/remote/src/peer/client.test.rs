use bytes::{BufMut, Bytes, BytesMut};
use prost::Message;

use super::{ClientSettings, PeerClient, PeerFailure, split};
use crate::peer::RangeIdentity;
use crate::peer::wire::{RangeAnswer, ReadStatus};

#[test]
fn an_answer_splits_into_its_header_and_its_bytes() {
    let header = RangeAnswer {
        status: ReadStatus::Served as i32,
        length: 3,
        ..RangeAnswer::default()
    }
    .encode_to_vec();
    let mut body = BytesMut::new();
    body.put_u32(header.len() as u32);
    body.put_slice(&header);
    body.put_slice(b"abc");
    let (answer, rest) = split::<RangeAnswer>(body.freeze()).unwrap();
    assert_eq!(answer.length, 3);
    assert_eq!(rest.as_ref(), b"abc");
    assert!(matches!(
        split::<RangeAnswer>(Bytes::from_static(&[0, 0])),
        Err(PeerFailure::Transport(_))
    ));
    assert!(matches!(
        split::<RangeAnswer>(Bytes::from_static(&[0, 0, 0, 9, 1])),
        Err(PeerFailure::Transport(_))
    ));
}

#[test]
fn reads_past_the_grant_are_busy_without_a_round_trip() {
    let client = PeerClient::new(
        RangeIdentity::from_secret(&[1u8; 32]).unwrap(),
        "n/i".into(),
        ClientSettings {
            concurrency_limit: 2,
            ..ClientSettings::default()
        },
    );
    let first = client.take_turn("peer").ok().unwrap();
    let second = client.take_turn("peer").ok().unwrap();
    assert!(matches!(
        client.take_turn("peer"),
        Err(PeerFailure::Busy { .. })
    ));
    drop(first);
    let third = client.take_turn("peer").ok().unwrap();
    client.note_granted("peer", 3);
    let fourth = client.take_turn("peer").ok().unwrap();
    drop((second, third, fourth));
    assert_eq!(PeerClient::request_id().len(), 16);
}
