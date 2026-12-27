use super::*;

fn address(text: &str) -> IpAddr {
    text.parse().unwrap()
}

/// An ICMP message with its sum in place.
fn summed(mut message: Vec<u8>) -> Vec<u8> {
    let sum = checksum(&message);
    message[2..4].copy_from_slice(&sum.to_be_bytes());
    message
}

fn request(identifier: u16, sequence: u16, data: &[u8]) -> Vec<u8> {
    let mut message = vec![8, 0, 0, 0];
    message.extend(identifier.to_be_bytes());
    message.extend(sequence.to_be_bytes());
    message.extend(data);
    summed(message)
}

fn packet(from: [u8; 4], to: [u8; 4], hops: u8, message: &[u8]) -> Vec<u8> {
    let total = u16::try_from(20 + message.len()).unwrap();
    let mut packet = vec![0x45, 0];
    packet.extend(total.to_be_bytes());
    packet.extend([0, 1, 0x40, 0, hops, 1, 0, 0]);
    packet.extend(from);
    packet.extend(to);
    packet.extend(message);
    packet
}

#[test]
fn an_echo_request_is_taken_out_of_its_packet() {
    let message = request(0x1234, 7, b"abcdefgh");
    let sent = packet([10, 0, 0, 2], [192, 0, 2, 9], 9, &message);
    let (from, to, hops, place) = parts_of_v4(&sent).unwrap();
    assert_eq!((from, to), (address("10.0.0.2"), address("192.0.2.9")));
    let taken = EchoRequest::of(to, hops, sent[place].to_vec()).unwrap();
    assert_eq!((taken.hops, taken.identifier()), (9, 0x1234));
    assert_eq!(taken.header()[..], message[..8]);
    // What the link padded behind the packet is not its message's.
    let padded = [sent.clone(), vec![0; 10]].concat();
    assert_eq!(parts_of_v4(&padded).unwrap().3, 20..36);

    // No packet: cut short, of another version, a header of less than its fixed part, a fragment,
    // another protocol.
    assert!(parts_of_v4(&sent[..sent.len() - 1]).is_none());
    assert!(parts_of_v4(&[]).is_none());
    for (at, byte) in [(0, 0x65), (0, 0x44), (6, 0x20), (7, 1), (9, 17)] {
        let mut broken = sent.clone();
        broken[at] = byte;
        assert!(parts_of_v4(&broken).is_none(), "{at}: {byte}");
    }
}

#[test]
fn what_is_no_echo_request_is_passed_over() {
    let v4 = address("192.0.2.9");
    let whole = request(1, 1, b"");
    assert!(EchoRequest::of(v4, 64, whole.clone()).is_some());
    assert!(EchoRequest::of(v4, 0, whole.clone()).is_none(), "no hop");
    assert!(EchoRequest::of(v4, 64, whole[..7].to_vec()).is_none());
    let mut wrong_sum = whole.clone();
    wrong_sum[7] ^= 1;
    assert!(EchoRequest::of(v4, 64, wrong_sum).is_none());
    for (at, byte) in [(0, 13), (0, 0), (1, 1)] {
        let mut other = whole.clone();
        other[at] = byte;
        other[2..4].fill(0);
        assert!(EchoRequest::of(v4, 64, summed(other)).is_none());
    }
    // An ICMPv6 request has a type of its own, and a sum the kernel has checked.
    let v6 = address("2001:db8::9");
    assert!(EchoRequest::of(v6, 64, vec![128, 0, 9, 9, 0, 1, 0, 1]).is_some());
    assert!(EchoRequest::of(v6, 64, whole).is_none());
}

#[test]
fn a_reply_carries_the_guest_s_identifier() {
    let v4 = address("192.0.2.9");
    let mut reply = request(0x9999, 7, b"abc");
    reply[0] = 0;
    assert!(address_reply(&mut reply, v4, 0x1234));
    assert_eq!(reply[..2], [0, 0]);
    assert_eq!(reply[4..], [0x12, 0x34, 0, 7, b'a', b'b', b'c']);
    assert_eq!(checksum(&reply), 0);
    // The kernel fills the sum of ICMPv6.
    let v6 = address("2001:db8::9");
    let mut reply = vec![129, 0, 7, 7, 0, 9, 0, 7];
    assert!(address_reply(&mut reply, v6, 0x1234));
    assert_eq!(reply, [129, 0, 0, 0, 0x12, 0x34, 0, 7]);
    // Neither another message nor a piece of one.
    assert!(!address_reply(&mut request(1, 1, b""), v4, 1));
    assert!(!address_reply(&mut [0, 0, 0], v4, 1));
}

fn error(kind: u8, code: u8, info: u32) -> IcmpError {
    IcmpError {
        kind,
        code,
        info,
        head: [0; 8],
    }
}

#[test]
fn an_icmp_error_quotes_the_guests_packet() {
    let quote = Quote {
        protocol: UDP,
        from: address("10.0.0.2"),
        to: address("192.0.2.9"),
        head: [0x13, 0x88, 0x1b, 0x62, 0, 20, 0, 0],
        length: 20,
    };
    let message = error_message(&error(3, 3, 0), &quote);
    assert_eq!(message.len(), 8 + 20 + 8);
    assert_eq!(&message[..2], &[3, 3]);
    // The message and its quoted header each sum to zero.
    assert_eq!(checksum(&message), 0);
    assert_eq!(checksum(&message[8..28]), 0);
    let quoted = &message[8..];
    assert_eq!(quoted[0], 0x45);
    assert_eq!(u16::from_be_bytes([quoted[2], quoted[3]]), 20 + 20);
    assert_eq!(quoted[9], 17);
    assert_eq!(&quoted[12..16], &[10, 0, 0, 2]);
    assert_eq!(&quoted[16..20], &[192, 0, 2, 9]);
    assert_eq!(quoted[20..], quote.head);

    let message = error_message(&error(3, 4, 1_400), &quote);
    assert_eq!(u16::from_be_bytes([message[6], message[7]]), 1_400);
    assert_eq!(checksum(&message), 0);

    let quote = Quote {
        from: address("fd00::2"),
        to: address("2001:db8::9"),
        ..quote
    };
    let message = error_message(&error(2, 0, 70_000), &quote);
    assert_eq!(message.len(), 8 + 40 + 8);
    assert_eq!(&message[2..4], &[0, 0]);
    assert_eq!(message[4..8], 70_000u32.to_be_bytes());
    assert_eq!(message[8], 0x60);
    assert_eq!(message[8 + 6], 17);
    let from = "fd00::2".parse::<Ipv6Addr>().unwrap().octets();
    assert_eq!(message[8 + 8..8 + 24], from);
}

/// A route trace sends requests one after the other, and an error may come behind the next.
#[test]
fn an_error_s_quote_names_the_request_it_is_about() {
    let (from, to) = (address("10.0.0.2"), address("192.0.2.9"));
    let last = EchoRequest::of(to, 1, request(5, 9, b"")).unwrap().header();
    let of = |sequence: u8| {
        let mut about = error(11, 0, 0);
        about.head = [8, 0, 0, 0, 0x77, 0x77, 0, sequence];
        Quote::of_echo(from, to, last, 8, &about)
    };
    assert_eq!(of(9).head, last, "as the guest sent it");
    assert_eq!(of(8).head, [8, 0, 0, 0, 0, 5, 0, 8]);
    assert_eq!(of(8).protocol, 1);
}

proptest::proptest! {
    /// Whatever a guest writes, a message is taken from inside its packet or not at all.
    #[test]
    fn a_packet_of_any_bytes_is_read_within_its_bounds(
        mut bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..96),
        shaped in proptest::bool::ANY,
    ) {
        if shaped && bytes.len() >= 20 {
            bytes[0] = 0x45 + (bytes[0] & 3);
            let total = u16::try_from(bytes.len()).unwrap();
            bytes[2..4].copy_from_slice(&total.to_be_bytes());
            bytes[6..8].fill(0);
            bytes[9] = 1;
        }
        if let Some((_, to, hops, place)) = parts_of_v4(&bytes) {
            let message = bytes[place].to_vec();
            if let Some(request) = EchoRequest::of(to, hops, message) {
                proptest::prop_assert!(request.message.len() >= HEADER && hops > 0);
            }
        }
        for source in ["192.0.2.9", "2001:db8::9"] {
            let _ = address_reply(&mut bytes.clone(), address(source), 1);
        }
    }
}
