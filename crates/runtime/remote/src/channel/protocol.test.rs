use agentrun_node_channel::remote::v1 as wire;
use prost::Message;

use super::{
    Decoded, answer_carries_descriptor, answer_kind, decode_request, envelope, request_kind,
};

fn encoded(version: Option<wire::Version>, request: Option<wire::request::Request>) -> Vec<u8> {
    wire::Request { version, request }.encode_to_vec()
}

#[test]
fn a_request_of_this_major_decodes_whatever_its_minor() {
    let frame = encoded(
        Some(wire::Version { major: 1, minor: 7 }),
        Some(wire::request::Request::List(wire::List {})),
    );
    match decode_request(&frame) {
        Decoded::Request(request) => assert_eq!(request_kind(&request), "list"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn another_major_or_no_version_is_refused() {
    let frame = encoded(
        Some(wire::Version { major: 2, minor: 0 }),
        Some(wire::request::Request::Hello(wire::Hello {})),
    );
    assert!(matches!(decode_request(&frame), Decoded::Refuse(_)));
    let frame = encoded(None, Some(wire::request::Request::Hello(wire::Hello {})));
    assert!(matches!(decode_request(&frame), Decoded::Refuse(_)));
}

#[test]
fn a_member_of_a_later_minor_is_unsupported() {
    let mut frame = encoded(Some(wire::Version { major: 1, minor: 9 }), None);
    // Field 99, length-delimited, empty: a request kind this build does not know.
    frame.extend_from_slice(&[0x9a, 0x06, 0x00]);
    assert!(matches!(decode_request(&frame), Decoded::Unsupported(_)));
}

#[test]
fn an_undecodable_frame_is_refused() {
    assert!(matches!(
        decode_request(&[
            0x08, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01
        ]),
        Decoded::Refuse(_)
    ));
}

#[test]
fn only_an_opened_root_carries_a_descriptor() {
    let opened = wire::answer::Answer::OpenedRootfs(wire::OpenedRootfs::default());
    assert!(answer_carries_descriptor(&opened));
    assert_eq!(answer_kind(&opened), "opened_rootfs");
    let closed = wire::answer::Answer::Closed(wire::Closed {});
    assert!(!answer_carries_descriptor(&closed));
    let answer = envelope(closed);
    assert_eq!(answer.version, Some(wire::Version { major: 1, minor: 0 }));
}
