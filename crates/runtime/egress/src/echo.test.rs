use super::*;

fn key(destination: &str, identifier: u16) -> EchoKey {
    EchoKey {
        guest: "10.0.0.2".parse().unwrap(),
        destination: destination.parse().unwrap(),
        identifier,
    }
}

fn request(length: usize) -> EchoRequest {
    EchoRequest {
        hops: 64,
        message: vec![0; length],
    }
}

#[test]
fn a_guest_pings_a_few_destinations_at_once() {
    let mut sessions = EchoSessions::default();
    let mut open = Vec::new();
    for identifier in 0..SESSIONS as u16 {
        let key = key("192.0.2.9", identifier);
        assert_eq!(
            sessions.offer(key, request(8)),
            EchoOffered::New(request(8))
        );
        open.push(sessions.open(key, request(8)));
    }
    let more = key("192.0.2.10", 0);
    assert_eq!(sessions.offer(more, request(8)), EchoOffered::Sessions);
    // One that ended makes room.
    drop(open.remove(3));
    assert_eq!(
        sessions.offer(more, request(8)),
        EchoOffered::New(request(8))
    );
}

/// A session's flow place pays for one message of the largest size.
#[test]
fn a_session_holds_two_requests_or_a_large_one() {
    let mut sessions = EchoSessions::default();
    let key = key("192.0.2.9", 1);
    let mut mailbox = sessions.open(key, request(8));
    let large = request(udp::LARGE + 1);
    assert_eq!(sessions.offer(key, large.clone()), EchoOffered::Full);
    assert_eq!(sessions.offer(key, request(9)), EchoOffered::Delivered);
    assert_eq!(sessions.offer(key, request(10)), EchoOffered::Full);
    for length in [8, 9] {
        assert_eq!(mailbox.try_recv().unwrap(), request(length));
    }
    assert_eq!(sessions.offer(key, large.clone()), EchoOffered::Delivered);
    assert_eq!(mailbox.try_recv().unwrap(), large);
}

#[test]
fn a_ping_is_judged_as_the_icmp_of_its_family() {
    let of = |address: &str| transport(address.parse().unwrap());
    assert_eq!(of("192.0.2.9"), FlowTransport::Icmp);
    assert_eq!(of("2001:db8::9"), FlowTransport::Icmpv6);
}
