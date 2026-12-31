use std::collections::VecDeque;
use std::io;

use super::*;
use crate::{LinkQuery, LinkRequest, RouteRequest};

/// A netlink message the kernel would send: header, then `body`.
fn message(kind: u16, flags: u16, sequence: u32, body: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&((16 + body.len()) as u32).to_ne_bytes());
    bytes.extend_from_slice(&kind.to_ne_bytes());
    bytes.extend_from_slice(&flags.to_ne_bytes());
    bytes.extend_from_slice(&sequence.to_ne_bytes());
    bytes.extend_from_slice(&0u32.to_ne_bytes());
    bytes.extend_from_slice(body);
    while bytes.len() % 4 != 0 {
        bytes.push(0);
    }
    bytes
}

/// An error message: 0 acknowledges, a negative errno refuses.
fn error(sequence: u32, code: i32) -> Vec<u8> {
    let mut body = code.to_ne_bytes().to_vec();
    // The request's header, which the kernel echoes.
    body.extend_from_slice(&[0u8; 16]);
    message(2, 0, sequence, &body)
}

/// A link's description: `ifinfomsg` with the index.
fn link(sequence: u32, index: i32) -> Vec<u8> {
    let mut body = vec![0u8, 0, 0, 0];
    body.extend_from_slice(&index.to_ne_bytes());
    body.extend_from_slice(&[0u8; 8]);
    message(16, 0x2, sequence, &body)
}

fn done(sequence: u32) -> Vec<u8> {
    message(3, 0x2, sequence, &0i32.to_ne_bytes())
}

/// The sequence number of a sent message.
fn sequence_of(sent: &[u8]) -> u32 {
    u32::from_ne_bytes([sent[8], sent[9], sent[10], sent[11]])
}

type Answer = Box<dyn FnMut(u32) -> Vec<io::Result<Vec<u8>>>>;

/// A kernel socket stood in for: it records each message sent and answers it with the
/// datagrams its script makes from the message's sequence number.
struct FakeKernel {
    sent: Vec<Vec<u8>>,
    waiting: VecDeque<io::Result<Vec<u8>>>,
    answer: Answer,
    /// The bytes a send takes, where it takes part of a message.
    takes: Option<usize>,
}

impl FakeKernel {
    fn new(answer: impl FnMut(u32) -> Vec<io::Result<Vec<u8>>> + 'static) -> Self {
        FakeKernel {
            sent: Vec::new(),
            waiting: VecDeque::new(),
            answer: Box::new(answer),
            takes: None,
        }
    }
}

impl Datagrams for FakeKernel {
    fn send(&mut self, message: &[u8]) -> io::Result<usize> {
        self.sent.push(message.to_vec());
        let answers = (self.answer)(sequence_of(message));
        self.waiting.extend(answers);
        Ok(self.takes.unwrap_or(message.len()))
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let datagram = self
            .waiting
            .pop_front()
            .unwrap_or_else(|| Err(io::Error::from(io::ErrorKind::WouldBlock)))?;
        buffer[..datagram.len()].copy_from_slice(&datagram);
        Ok(datagram.len())
    }
}

fn link_up(index: u32) -> LinkRequest {
    LinkRequest {
        index,
        up: Some(true),
        mtu: Some(1500),
        ipv6_addr_gen_mode: None,
    }
}

#[cfg(not(target_os = "linux"))]
#[test]
fn the_socket_is_unsupported_off_linux() {
    assert!(matches!(
        NetlinkSocket::open(),
        Err(Error::Unsupported { .. })
    ));
}

#[test]
fn a_request_is_sent_as_encoded_and_waits_for_its_own_acknowledgement() {
    // A stale acknowledgement and a message of another kind come first, then the request's.
    let kernel = FakeKernel::new(|sequence| {
        let mut datagram = error(sequence + 100, 0);
        datagram.extend(message(24, 0, sequence, &[0u8; 12]));
        vec![Ok(datagram), Ok(error(sequence, 0))]
    });
    let mut socket = NetlinkSocket::over(kernel);
    socket.execute(&link_up(7)).unwrap();
    socket.execute(&link_up(8)).unwrap();
    let sent = &socket.transport.sent;
    assert_eq!(sent.len(), 2);
    // The bytes on the wire are the request's encoding under the socket's sequence numbers,
    // which start at 1 and rise by one a request.
    assert_eq!(sent[0], link_up(7).encode(1).unwrap());
    assert_eq!(sent[1], link_up(8).encode(2).unwrap());
    assert!(socket.transport.waiting.is_empty());
}

#[test]
fn a_refusal_answers_the_kernels_errno() {
    let kernel = FakeKernel::new(|sequence| vec![Ok(error(sequence, -17))]);
    let mut socket = NetlinkSocket::over(kernel);
    let request = RouteRequest {
        index: 2,
        gateway: "10.0.0.1".parse().unwrap(),
        destination: None,
        origin: crate::RouteOrigin::Boot,
    };
    match socket.execute(&request) {
        Err(Error::Kernel { errno, request, .. }) => {
            assert_eq!(errno, 17);
            assert_eq!(request, RouteRequest::NAME);
        }
        other => panic!("expected the kernel's refusal, got {other:?}"),
    }
}

#[test]
fn a_socket_that_takes_part_of_a_request_or_fails_is_a_typed_error() {
    let mut kernel = FakeKernel::new(|_| Vec::new());
    kernel.takes = Some(4);
    let mut socket = NetlinkSocket::over(kernel);
    assert!(matches!(
        socket.execute(&link_up(1)),
        Err(Error::Reply { .. })
    ));
    // No answer comes: the socket's error (a receive timeout) is the request's.
    let mut socket = NetlinkSocket::over(FakeKernel::new(|_| Vec::new()));
    assert!(matches!(
        socket.execute(&link_up(1)),
        Err(Error::Socket { .. })
    ));
    // A malformed answer is refused.
    let mut socket =
        NetlinkSocket::over(FakeKernel::new(|_| vec![Ok(vec![1, 2, 3, 4, 5, 6, 7, 8])]));
    assert!(matches!(
        socket.execute(&link_up(1)),
        Err(Error::Reply { .. })
    ));
    // An invalid request is refused before anything is sent.
    let mut socket = NetlinkSocket::over(FakeKernel::new(|_| Vec::new()));
    assert!(matches!(
        socket.link_index("a-name-longer-than-fifteen"),
        Err(Error::Invalid { .. })
    ));
    assert!(socket.transport.sent.is_empty());
}

#[test]
fn a_link_query_answers_the_index_of_its_own_reply() {
    let kernel = FakeKernel::new(|sequence| {
        // Another query's description, then this one's, split over two datagrams.
        vec![Ok(link(sequence + 1, 99)), Ok(link(sequence, 3))]
    });
    let mut socket = NetlinkSocket::over(kernel);
    assert_eq!(socket.link_index("eth0").unwrap(), 3);
    assert_eq!(
        socket.transport.sent[0],
        LinkQuery {
            name: "eth0".into()
        }
        .encode(1)
        .unwrap()
    );
}

#[test]
fn a_link_query_with_no_such_link_is_refused() {
    let kernel = FakeKernel::new(|sequence| vec![Ok(done(sequence))]);
    let mut socket = NetlinkSocket::over(kernel);
    match socket.link_index("missing0") {
        Err(Error::Reply { reason, .. }) => assert_eq!(reason, "no link of that name"),
        other => panic!("expected no link, got {other:?}"),
    }
    // The kernel's own refusal (no such device) comes back as its errno.
    let kernel = FakeKernel::new(|sequence| vec![Ok(error(sequence, -19))]);
    let mut socket = NetlinkSocket::over(kernel);
    assert!(matches!(
        socket.link_index("missing0"),
        Err(Error::Kernel { errno: 19, .. })
    ));
    // A link message with a negative index is malformed.
    let kernel = FakeKernel::new(|sequence| vec![Ok(link(sequence, -1))]);
    let mut socket = NetlinkSocket::over(kernel);
    assert!(matches!(
        socket.link_index("eth0"),
        Err(Error::Reply { .. })
    ));
}

#[test]
fn sequence_numbers_wrap_past_zero() {
    let kernel = FakeKernel::new(|sequence| vec![Ok(error(sequence, 0))]);
    let mut socket = NetlinkSocket::over(kernel);
    socket.sequence = u32::MAX;
    socket.execute(&link_up(1)).unwrap();
    socket.execute(&link_up(1)).unwrap();
    let sequences: Vec<u32> = socket
        .transport
        .sent
        .iter()
        .map(|m| sequence_of(m))
        .collect();
    assert_eq!(sequences, [1, 2]);
}

#[cfg(target_os = "linux")]
#[test]
fn the_socket_finds_loopback() {
    // Linux only: rtnetlink exists only there. Reading a link needs no privilege.
    let mut socket = NetlinkSocket::open().unwrap();
    let index = socket.link_index("lo").unwrap();
    assert!(index >= 1);
    assert!(socket.link_index("no-such-link0").is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn a_refused_request_answers_the_kernels_errno() {
    // Linux only. A link index no link holds is refused (ENODEV), with or without privilege
    // (EPERM): either way the kernel's errno comes back as a typed refusal.
    let mut socket = NetlinkSocket::open().unwrap();
    let request = crate::LinkRequest {
        index: i32::MAX as u32,
        up: Some(true),
        mtu: None,
        ipv6_addr_gen_mode: None,
    };
    assert!(matches!(
        socket.execute(&request),
        Err(Error::Kernel { .. })
    ));
}
