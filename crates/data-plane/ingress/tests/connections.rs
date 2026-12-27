//! What bounds a client's connection: an idle one, a slow head, an exchange on which nothing
//! moves, and a stop. The bounds are short here and the clock is the real one: a paused clock
//! runs ahead while a task waits for a socket.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::{Duration, Instant};

use agentrun_dp_ingress::{AdmissionBounds, ClientBounds, ConnectionBounds, METRICS};
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const HOST: &str = "ingress.example.com";

fn millis(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A cell with one owner that behaves so, and a public ingress with these bounds.
async fn cell(behavior: Behavior, head: u64, idle: u64, silence: Option<u64>) -> Harness {
    let owner = fake_owner().await;
    owner.set(behavior);
    let control = FakeControl::default();
    control.route_tag_to(&owner.origin());
    let options = Options {
        admission: relays(1),
        connection: ConnectionBounds {
            head: millis(head),
            idle: millis(idle),
            silence: silence.map(millis),
        },
        ..Options::default()
    };
    start(control, options).await
}

fn head(rest: &str) -> String {
    let target = path_target(8080, "/", &ticket(ID, 8080));
    format!("GET {target} HTTP/1.1\r\nHost: {HOST}\r\n{rest}\r\n")
}

/// Reads until the head of an answer is whole.
async fn read_head(stream: &mut TcpStream) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.unwrap());
    }
    String::from_utf8(head).unwrap()
}

/// The time until the other end closes `stream`; what arrives before is dropped.
async fn closed_after(stream: &mut TcpStream) -> Duration {
    let started = Instant::now();
    let mut buffer = [0; 1024];
    let closing = async { while matches!(stream.read(&mut buffer).await, Ok(1..)) {} };
    tokio::time::timeout(Duration::from_secs(10), closing)
        .await
        .expect("the connection closes");
    started.elapsed()
}

/// Waits until the one relay permit is free again.
async fn permit_is_free(h: &Harness) {
    let target = path_target(8080, "/", &ticket(ID, 8080));
    for _ in 0..500 {
        let mut stream = TcpStream::connect(h.address).await.unwrap();
        let request = format!("GET {target} HTTP/1.1\r\nHost: {HOST}\r\n\r\n");
        stream.write_all(request.as_bytes()).await.unwrap();
        if read_head(&mut stream).await.starts_with("HTTP/1.1 200") {
            return;
        }
        tokio::time::sleep(millis(10)).await;
    }
    panic!("the permit is still held");
}

/// A cell whose replica has these bounds of clients.
async fn crowded(connections: usize, per_address: usize) -> Harness {
    let owner = fake_owner().await;
    let control = FakeControl::default();
    control.route_tag_to(&owner.origin());
    let options = Options {
        clients: ClientBounds {
            connections,
            per_address,
        },
        ..Options::default()
    };
    start(control, options).await
}

#[tokio::test]
async fn one_client_too_many_waits_until_another_leaves() {
    // Read before the first: the listener waits for a place as soon as the eighth is in.
    let waits = METRICS.accept_waits_total.get(());
    let h = crowded(8, 0).await;
    let mut silent = Vec::new();
    for _ in 0..8 {
        silent.push(TcpStream::connect(h.address).await.unwrap());
    }
    let mut ninth = TcpStream::connect(h.address).await.unwrap();
    ninth.write_all(head("").as_bytes()).await.unwrap();
    let early = tokio::time::timeout(millis(300), ninth.read_u8()).await;
    assert!(early.is_err(), "the ninth is answered: {early:?}");
    assert!(METRICS.accept_waits_total.get(()) > waits);
    silent.pop();
    assert!(read_head(&mut ninth).await.starts_with("HTTP/1.1 200"));
}

#[tokio::test]
async fn an_address_with_too_many_silent_connections_loses_its_oldest() {
    let h = crowded(64, 4).await;
    // Those that carried a request with a ticket are in no crowd.
    let mut known = Vec::new();
    for _ in 0..6 {
        let mut client = TcpStream::connect(h.address).await.unwrap();
        client.write_all(head("").as_bytes()).await.unwrap();
        assert!(read_head(&mut client).await.starts_with("HTTP/1.1 200"));
        known.push(client);
    }
    let mut silent = Vec::new();
    for _ in 0..5 {
        silent.push(TcpStream::connect(h.address).await.unwrap());
    }
    closed_after(&mut silent[0]).await;
    for client in silent.iter_mut().skip(1).chain(&mut known) {
        client.write_all(head("").as_bytes()).await.unwrap();
        assert!(read_head(client).await.starts_with("HTTP/1.1 200"));
    }
}

#[tokio::test]
async fn a_sandbox_at_its_bound_leaves_room_for_another() {
    let owner = fake_owner().await;
    owner.set(Behavior::Quiet);
    let control = FakeControl::default();
    control.route_tag_to(&owner.origin());
    let options = Options {
        admission: AdmissionBounds {
            sandbox: 2,
            ..relays(64)
        },
        ..Options::default()
    };
    let h = start(control, options).await;
    let request = |id: &str| format!("GET {} HTTP/1.1\r\nHost: {HOST}\r\n\r\n", target_of(id));
    let other = sibling(7);
    let mut held = Vec::new();
    for (id, status) in [
        (ID, "200"),
        (ID, "200"),
        (ID, "429"),
        (other.as_str(), "200"),
    ] {
        let mut client = TcpStream::connect(h.address).await.unwrap();
        client.write_all(request(id).as_bytes()).await.unwrap();
        let head = read_head(&mut client).await;
        assert!(
            head.starts_with(&format!("HTTP/1.1 {status}")),
            "{id}: {head}"
        );
        held.push(client);
    }
}

#[tokio::test]
async fn a_client_that_stops_reading_gives_its_permit_back() {
    // Long enough that a host which stands still for a moment is not taken for the client.
    let h = cell(Behavior::Flood, 10_000, 10_000, Some(1_500)).await;
    let mut stopped = TcpStream::connect(h.address).await.unwrap();
    stopped.write_all(head("").as_bytes()).await.unwrap();
    stopped.read_exact(&mut [0; 64 * 1024]).await.unwrap();
    let started = Instant::now();
    permit_is_free(&h).await;
    assert!(
        started.elapsed() >= millis(1_000),
        "{:?}",
        started.elapsed()
    );
    drop(stopped);
}

#[tokio::test]
async fn an_answer_that_goes_silent_ends() {
    let h = cell(Behavior::Quiet, 10_000, 10_000, Some(400)).await;
    let mut client = TcpStream::connect(h.address).await.unwrap();
    client.write_all(head("").as_bytes()).await.unwrap();
    read_head(&mut client).await;
    let waited = closed_after(&mut client).await;
    assert!(
        waited >= millis(300) && waited < millis(5_000),
        "{waited:?}"
    );
    permit_is_free(&h).await;
}

#[tokio::test]
async fn an_exchange_that_moves_slowly_lives() {
    // One byte each 50 ms to the client, for four times the bound.
    let h = cell(Behavior::Drip(24, millis(50)), 200, 200, Some(300)).await;
    let raw = send_raw(h.address, head("Connection: close\r\n").as_bytes()).await;
    assert_eq!((raw.status, raw.body.len()), (200, 24));
    // The same the other way: an upload longer than each bound, with no answer until its end.
    let h = cell(Behavior::Echo, 200, 200, Some(300)).await;
    let mut client = TcpStream::connect(h.address).await.unwrap();
    let request = head("Content-Length: 24\r\nConnection: close\r\n").replace("GET", "POST");
    client.write_all(request.as_bytes()).await.unwrap();
    for _ in 0..24 {
        tokio::time::sleep(millis(50)).await;
        client.write_all(b"x").await.unwrap();
    }
    let raw = read_raw(&mut client).await;
    assert_eq!((raw.status, raw.body.len()), (200, 24));
}

#[tokio::test]
async fn an_idle_connection_takes_another_request_until_its_bound() {
    let h = cell(Behavior::Echo, 200, 800, Some(200)).await;
    let mut client = TcpStream::connect(h.address).await.unwrap();
    for _ in 0..3 {
        // Longer than a head may take and than an exchange may be silent.
        tokio::time::sleep(millis(400)).await;
        client.write_all(head("").as_bytes()).await.unwrap();
        assert!(read_head(&mut client).await.starts_with("HTTP/1.1 200"));
    }
    let waited = closed_after(&mut client).await;
    assert!(
        waited >= millis(700) && waited < millis(5_000),
        "{waited:?}"
    );
}

#[tokio::test]
async fn a_head_that_trickles_in_ends_with_its_bound() {
    let h = cell(Behavior::Echo, 400, 10_000, None).await;
    let client = TcpStream::connect(h.address).await.unwrap();
    let (mut read, mut write) = client.into_split();
    let started = Instant::now();
    let trickle = tokio::spawn(async move {
        for byte in head("").bytes() {
            if write.write_all(&[byte]).await.is_err() {
                break;
            }
            tokio::time::sleep(millis(40)).await;
        }
        write
    });
    let _ = read.read(&mut [0; 64]).await;
    let waited = started.elapsed();
    assert!(
        waited >= millis(350) && waited < millis(5_000),
        "{waited:?}"
    );
    trickle.abort();
}

/// Opens a WebSocket and moves one message.
async fn websocket(h: &Harness) -> TcpStream {
    let mut stream = TcpStream::connect(h.address).await.unwrap();
    let request = head(
        "Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n",
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    assert!(read_head(&mut stream).await.starts_with("HTTP/1.1 101"));
    echo(&mut stream).await;
    stream
}

async fn echo(stream: &mut TcpStream) {
    stream.write_all(b"hello").await.unwrap();
    let mut echoed = [0; 5];
    stream.read_exact(&mut echoed).await.unwrap();
    assert_eq!(&echoed, b"hello");
}

#[tokio::test]
async fn a_tunnel_ends_only_by_its_own_silence() {
    let h = cell(Behavior::Upgrade, 200, 200, Some(1_000)).await;
    let mut stream = websocket(&h).await;
    for _ in 0..3 {
        // Longer than a head may take and than a connection may be idle.
        tokio::time::sleep(millis(500)).await;
        echo(&mut stream).await;
    }
    let waited = closed_after(&mut stream).await;
    assert!(
        waited >= millis(900) && waited < millis(5_000),
        "{waited:?}"
    );
}

#[tokio::test]
async fn a_stop_closes_an_idle_connection_at_once_and_an_open_stream_at_its_end() {
    let h = cell(Behavior::Upgrade, 10_000, 10_000, None).await;
    let mut tunnel = websocket(&h).await;
    let mut idle = TcpStream::connect(h.address).await.unwrap();
    let mut kept = TcpStream::connect(h.address).await.unwrap();
    kept.write_all(format!("GET /livez HTTP/1.1\r\nHost: {HOST}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    assert!(read_head(&mut kept).await.starts_with("HTTP/1.1 200"));
    tokio::time::sleep(millis(50)).await;
    let stopping = tokio::spawn({
        let drain = std::sync::Arc::clone(&h.drain);
        async move { drain.stop(stop(0, 1_000), std::future::pending()).await }
    });
    assert!(closed_after(&mut idle).await < millis(500));
    assert!(closed_after(&mut kept).await < millis(500));
    echo(&mut tunnel).await;
    let waited = closed_after(&mut tunnel).await;
    assert!(
        waited >= millis(300) && waited < millis(3_000),
        "{waited:?}"
    );
    assert!(stopping.await.unwrap().ended >= 1);
}

/// The status, and whether the answer closes the connection.
async fn ask(stream: &mut TcpStream, request: &str) -> (u16, bool) {
    stream.write_all(request.as_bytes()).await.unwrap();
    let head = read_head(stream).await.to_ascii_lowercase();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, head.contains("connection: close"))
}

/// A balancer hears that the replica goes while the replica still serves.
#[tokio::test]
async fn a_request_whose_head_was_on_its_way_at_the_stop_is_answered_and_is_the_last() {
    let h = cell(Behavior::Echo, 10_000, 10_000, None).await;
    let whole = head("");
    let (first, rest) = whole.split_at(whole.len() / 2);
    let mut client = TcpStream::connect(h.address).await.unwrap();
    client.write_all(first.as_bytes()).await.unwrap();
    tokio::time::sleep(millis(50)).await;
    let stopping = tokio::spawn({
        let drain = std::sync::Arc::clone(&h.drain);
        async move { drain.stop(stop(0, 5_000), std::future::pending()).await }
    });
    while h.drain.is_open() {
        tokio::time::sleep(millis(5)).await;
    }
    client.write_all(rest.as_bytes()).await.unwrap();
    let answer = read_head(&mut client).await;
    assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
    assert!(answer.contains("retry-after: 1"), "{answer}");
    assert!(answer.contains("connection: close"), "{answer}");
    assert!(closed_after(&mut client).await < millis(500));
    assert_eq!(stopping.await.unwrap().ended, 0);
}

#[tokio::test]
async fn a_stopping_replica_says_so_and_serves_on_for_a_moment() {
    let h = cell(Behavior::Echo, 10_000, 10_000, None).await;
    let probe = |path: &str| format!("GET {path} HTTP/1.1\r\nHost: {HOST}\r\n\r\n");
    let mut kept = TcpStream::connect(h.address).await.unwrap();
    assert_eq!(ask(&mut kept, &probe("/readyz")).await, (200, false));
    // Half of a head, whose rest arrives when admission is closed.
    let mut half = TcpStream::connect(h.address).await.unwrap();
    let request = head("");
    let (first, rest) = request.split_at(20);
    half.write_all(first.as_bytes()).await.unwrap();

    let drain = std::sync::Arc::clone(&h.drain);
    let started = Instant::now();
    let stopping =
        tokio::spawn(async move { drain.stop(stop(1_000, 5_000), std::future::pending()).await });
    while h.drain.phase() == agentrun_dp_ingress::Phase::Open {
        tokio::time::sleep(millis(1)).await;
    }
    assert_eq!(ask(&mut kept, &probe("/readyz")).await, (503, true));
    let mut other = TcpStream::connect(h.address).await.unwrap();
    assert_eq!(ask(&mut other, &probe("/livez")).await, (200, true));
    let mut new = TcpStream::connect(h.address).await.unwrap();
    assert_eq!(ask(&mut new, &head("")).await, (200, true));
    assert!(started.elapsed() < millis(1_000));

    while h.drain.is_open() {
        tokio::time::sleep(millis(5)).await;
    }
    assert!(started.elapsed() >= millis(1_000));
    tokio::time::sleep(millis(50)).await;
    assert!(TcpStream::connect(h.address).await.is_err());
    assert_eq!(ask(&mut half, rest).await, (503, true));
    assert_eq!(stopping.await.unwrap().left, 0);
}

/// Many a small server of a guest speaks HTTP/1.0: that is its own hop's, and the client's
/// connection serves the next request.
#[tokio::test]
async fn an_owner_of_http_1_0_does_not_end_the_clients_connection() {
    let h = cell(Behavior::Http10, 10_000, 10_000, None).await;
    let mut client = TcpStream::connect(h.address).await.unwrap();
    for turn in 0..3 {
        client.write_all(head("").as_bytes()).await.unwrap();
        let answer = read_head(&mut client).await.to_ascii_lowercase();
        assert!(answer.starts_with("http/1.1 200 "), "{turn}: {answer}");
        assert!(!answer.contains("connection: close"), "{turn}: {answer}");
        let mut body = Vec::new();
        while !body.ends_with(b"0\r\n\r\n") {
            body.push(client.read_u8().await.unwrap());
        }
        assert_eq!(body.iter().filter(|byte| **byte == b'x').count(), 3);
    }
}

/// Some balancers probe with HTTP/1.0 and no header at all.
#[tokio::test]
async fn a_probe_needs_no_host() {
    let h = cell(Behavior::Echo, 10_000, 10_000, None).await;
    for path in ["/livez", "/readyz"] {
        let raw = send_raw(h.address, format!("GET {path} HTTP/1.0\r\n\r\n").as_bytes()).await;
        assert_eq!(raw.status, 200, "{path}");
    }
    let raw = send_raw(
        h.address,
        b"GET /readyz HTTP/1.1\r\nHost: a\r\nHost: b\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(raw.status, 400);
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let raw = send_raw(
        h.address,
        format!("GET {target} HTTP/1.0\r\n\r\n").as_bytes(),
    )
    .await;
    assert_eq!(raw.status, 400, "a request for a sandbox names its host");
}

/// A client that sends its whole body before it reads gets the refusal, and not a reset.
#[tokio::test]
async fn a_refusal_before_the_body_was_read_reaches_the_client() {
    let h = cell(Behavior::Echo, 10_000, 10_000, None).await;
    let body = vec![7u8; 1 << 20];
    let target = path_target(8080, "/", &expired_ticket(8080));
    for _ in 0..20 {
        let mut client = TcpStream::connect(h.address).await.unwrap();
        let head = format!(
            "POST {target} HTTP/1.1\r\nHost: {HOST}\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        client.write_all(head.as_bytes()).await.unwrap();
        client.write_all(&body).await.unwrap();
        let answer = read_head(&mut client).await;
        assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");
        // Its place is free within moments of the client's own close.
        client.shutdown().await.unwrap();
        assert!(closed_after(&mut client).await < millis(1_000));
    }
}
