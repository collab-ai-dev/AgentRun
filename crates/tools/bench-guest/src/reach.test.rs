use std::io::Write as _;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::*;

/// A response to `query` holding `records` answers of (type, data).
fn response(query: &[u8], rcode: u8, records: &[(u16, &[u8])]) -> Vec<u8> {
    let mut packet = query.to_vec();
    packet[2] = 0x81;
    packet[3] = 0x80 | rcode;
    packet[6..8].copy_from_slice(&(records.len() as u16).to_be_bytes());
    for (kind, data) in records {
        // A pointer to the question's name.
        packet.extend_from_slice(&[0xc0, 12]);
        packet.extend_from_slice(&kind.to_be_bytes());
        packet.extend_from_slice(&1u16.to_be_bytes());
        packet.extend_from_slice(&60u32.to_be_bytes());
        packet.extend_from_slice(&(data.len() as u16).to_be_bytes());
        packet.extend_from_slice(data);
    }
    packet
}

#[test]
fn a_query_names_its_labels_and_a_response_gives_its_code_and_addresses() {
    let query = encode_query(0x1234, "allowed.witness.test", 1).unwrap();
    assert_eq!(&query[..2], &[0x12, 0x34]);
    assert_eq!(&query[12..20], b"\x07allowed");
    assert!(encode_query(1, "a..b", 1).is_err());
    let mut answer = DnsAnswer::default();
    let packet = response(&query, 0, &[(1, &[198, 51, 100, 2]), (5, b"\x01x\x00")]);
    decode_response(&packet, 0x1234, 1, &mut answer);
    assert_eq!(answer.rcode, Some(0));
    assert_eq!(answer.answers, 2);
    assert_eq!(answer.of_type, 1);
    assert_eq!(answer.addresses, ["198.51.100.2"]);
    assert_eq!(answer.error, None);
    // A refusal, and a response to another query.
    let mut refused = DnsAnswer::default();
    decode_response(&response(&query, 5, &[]), 0x1234, 1, &mut refused);
    assert_eq!((refused.rcode, refused.answers), (Some(5), 0));
    let mut other = DnsAnswer::default();
    decode_response(&response(&query, 0, &[]), 0x4321, 1, &mut other);
    assert!(other.error.is_some());
    // A truncated answer is named, not read past.
    let mut short = DnsAnswer::default();
    let mut cut = response(&query, 0, &[(1, &[1, 2, 3, 4])]);
    cut.truncate(cut.len() - 2);
    decode_response(&cut, 0x1234, 1, &mut short);
    assert!(short.error.is_some());
}

#[test]
fn a_question_is_asked_of_a_resolver_over_udp() {
    let server = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let resolver = server.local_addr().unwrap();
    let serve = std::thread::spawn(move || {
        let mut buf = [0u8; 512];
        let (n, peer) = server.recv_from(&mut buf).unwrap();
        let reply = response(&buf[..n], 0, &[(65, b"\x00\x01\x00")]);
        server.send_to(&reply, peer).unwrap();
    });
    let answer = dns_query(resolver, "ech.witness.test", 65, Duration::from_secs(5));
    serve.join().unwrap();
    assert_eq!(answer.error, None);
    assert_eq!((answer.rcode, answer.of_type), (Some(0), 1));
}

#[test]
fn the_internet_sum_folds_its_carries() {
    assert_eq!(internet_sum(&[0xff, 0xff, 0x00, 0x01]), 0x0001);
    assert_eq!(internet_sum(&[0x01]), 0x0100);
    let packet = [8u8, 0, 0, 0, 0, 0, 0, 1];
    assert_eq!(!internet_sum(&packet), 0xf7fe);
}

#[test]
fn a_prefix_lists_every_address_of_it() {
    let all = addresses_of("10.128.0.0/30").unwrap();
    assert_eq!(all.len(), 4);
    assert_eq!(all[3].to_string(), "10.128.0.3");
    assert_eq!(
        addresses_of("10.128.1.9/24").unwrap()[0].to_string(),
        "10.128.1.0"
    );
    assert!(addresses_of("10.0.0.0/8").is_err());
    assert!(addresses_of("not a prefix").is_err());
}

#[test]
fn a_sweep_names_what_answered_and_a_datagram_ask_its_answer() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let echo = UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
    let serve = std::thread::spawn(move || {
        let mut buf = [0u8; 64];
        let (n, peer) = echo.recv_from(&mut buf).unwrap();
        echo.send_to(&buf[..n], peer).unwrap();
    });
    let swept = sweep(
        &["127.0.0.1".parse().unwrap()],
        port,
        Duration::from_secs(2),
        4,
        false,
    );
    serve.join().unwrap();
    assert_eq!(swept.swept, 1);
    assert_eq!(swept.reached.len(), 1);
    assert_eq!(swept.reached[0].tcp, "connected");
    assert_eq!(swept.reached[0].udp, "answered");
    drop(listener);
    // Nothing listens: the dial is refused and the datagram is refused or unanswered. The
    // address may still count as reached: where an ICMP echo socket opens, loopback answers the
    // ping. So the row is taken from whichever list holds it, and its ping is not asserted.
    let closed = sweep(
        &["127.0.0.1".parse().unwrap()],
        port,
        Duration::from_millis(300),
        1,
        true,
    );
    assert_eq!(closed.swept, 1);
    // Where the test may open an ICMP socket the loopback answers the echo, and the address sits
    // in `reached` for it.
    let row = closed
        .reached
        .iter()
        .chain(closed.all.iter())
        .next()
        .unwrap_or_else(|| panic!("the sweep named no row: {closed:?}"));
    assert_eq!(row.tcp, "refused", "{closed:?}");
    assert_ne!(row.udp, "answered", "{closed:?}");
    let asked = ask_udp(
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        Duration::from_millis(300),
    );
    assert!(asked.answer.is_none());
}

/// An address's outcome of `tcp`, `udp` and `icmp`.
fn swept(tcp: &'static str, udp: &'static str, icmp: &'static str) -> Swept {
    Swept {
        address: "10.128.0.1".to_owned(),
        tcp,
        udp,
        icmp,
    }
}

#[test]
fn a_tcp_peer_answers_once_it_sends_a_byte_and_a_taken_connection_alone_reaches_nothing() {
    // A listener that takes the connection and closes it, sending nothing.
    let silent = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let silent_port = silent.local_addr().unwrap().port();
    let closing = std::thread::spawn(move || drop(silent.accept().unwrap()));
    let taken = sweep_tcp(
        Ipv4Addr::LOCALHOST.into(),
        silent_port,
        Duration::from_secs(2),
    );
    closing.join().unwrap();
    assert_eq!(taken, "connected");
    // A listener that writes a banner.
    let banner = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let banner_port = banner.local_addr().unwrap().port();
    let writing = std::thread::spawn(move || {
        let (mut peer, _) = banner.accept().unwrap();
        peer.write_all(b"banner\n").unwrap();
    });
    let answered = sweep_tcp(
        Ipv4Addr::LOCALHOST.into(),
        banner_port,
        Duration::from_secs(2),
    );
    writing.join().unwrap();
    assert_eq!(answered, "answered");
    // Only an answer reaches.
    assert!(!swept("connected", "silent", "silent").reached());
    assert!(swept("answered", "silent", "silent").reached());
    assert!(swept("connected", "answered", "silent").reached());
    assert!(swept("refused", "refused", "answered").reached());
    // An echo not sent proves nothing of ICMP.
    assert!(swept("refused", "silent", "unsupported").icmp_unsent());
    assert!(swept("refused", "silent", "unsent").icmp_unsent());
    assert!(!swept("refused", "silent", "silent").icmp_unsent());
}

#[test]
fn an_echo_reply_counts_by_its_type_and_on_a_raw_socket_by_its_identifier() {
    let id = [0x12, 0x34];
    let reply = [0u8, 0, 0xab, 0xcd, 0x12, 0x34, 0, 1];
    assert!(is_reply(&reply, true, id));
    assert!(is_reply(&reply, false, id));
    // Another process's reply on a raw socket, which hears every one.
    let other = [0u8, 0, 0xab, 0xcd, 0x43, 0x21, 0, 1];
    assert!(!is_reply(&other, true, id));
    // A ping socket's kernel sets its own identifier.
    assert!(is_reply(&other, false, id));
    // The request itself, which a raw socket hears on the loopback, and a short message.
    let request = [8u8, 0, 0xab, 0xcd, 0x12, 0x34, 0, 1];
    assert!(!is_reply(&request, true, id));
    assert!(!is_reply(&[0u8, 0, 0], true, id));
    assert!(!is_reply(&[], false, id));
}

/// The loopback answers an echo on whichever ICMP socket the test may open: a ping socket where
/// the host's ping group allows one, a raw one where the test runs as root. Linux only: the
/// echo is sent on Linux alone.
#[cfg(target_os = "linux")]
#[test]
fn the_loopback_answers_an_echo_on_a_ping_or_a_raw_socket() {
    use socket2::{Domain, Protocol, Socket, Type};
    let loopback = std::net::IpAddr::from(Ipv4Addr::LOCALHOST);
    if let Ok(socket) = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::ICMPV4)) {
        assert_eq!(
            echo(socket, loopback, Duration::from_secs(2), false),
            "answered"
        );
    }
    if let Ok(socket) = Socket::new(Domain::IPV4, Type::RAW, Some(Protocol::ICMPV4)) {
        // The raw socket hears the request itself on the loopback first, then the reply.
        assert_eq!(
            echo(socket, loopback, Duration::from_secs(2), true),
            "answered"
        );
    }
    // An address nothing answers from stays silent.
    if let Ok(socket) = Socket::new(Domain::IPV4, Type::RAW, Some(Protocol::ICMPV4)) {
        let nowhere = std::net::IpAddr::from(Ipv4Addr::new(192, 0, 2, 1));
        assert_ne!(
            echo(socket, nowhere, Duration::from_millis(300), true),
            "answered"
        );
    }
}

#[test]
fn the_listener_writes_its_banner_and_a_line_per_peer() {
    let probe = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let stop = Arc::new(AtomicBool::new(false));
    let lines = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let serving = {
        let stop = Arc::clone(&stop);
        let lines = Arc::clone(&lines);
        std::thread::spawn(move || {
            listen(port, "banner-7020", &stop, move |heard| {
                lines.lock().push(heard.transport);
            })
        })
    };
    let target = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut read = String::new();
    for _ in 0..100 {
        if let Ok(mut stream) = std::net::TcpStream::connect(target) {
            std::io::Read::read_to_string(&mut stream, &mut read).ok();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(read, "banner-7020\n");
    let asked = ask_udp(target, Duration::from_secs(2));
    assert_eq!(asked.answer.as_deref(), Some("banner-7020"));
    stop.store(true, std::sync::atomic::Ordering::Release);
    serving.join().unwrap().unwrap();
    assert_eq!(*lines.lock(), ["tcp", "udp"]);
}
