use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::*;

#[test]
fn a_load_counts_its_operations_and_stops_at_its_time() {
    let stop = Arc::new(AtomicBool::new(false));
    let operations = load(2, Duration::from_millis(50), &stop);
    assert!(operations > 0);
}

#[test]
fn the_first_packet_is_timed_or_refused_past_its_budget() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let open = listener.local_addr().unwrap();
    let took = first_packet(open, Duration::from_secs(5), Duration::from_millis(1)).unwrap();
    assert!(took < Duration::from_secs(5));
    drop(listener);
    // A closed port of the loopback refuses every attempt.
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let refused = first_packet(closed, Duration::from_millis(60), Duration::from_millis(5));
    assert!(refused.is_err());
}

/// One request to `address`: the bytes read until the service's close, within 5 s.
fn ask(address: std::net::SocketAddr, request: &[u8], half_close: bool) -> Vec<u8> {
    use std::io::{Read as _, Write as _};
    let mut stream = std::net::TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream.write_all(request).unwrap();
    if half_close {
        stream.shutdown(std::net::Shutdown::Write).unwrap();
    }
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    answer
}

#[test]
fn an_http_request_is_answered_and_its_stream_closed_even_after_a_half_close() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let serving = {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || answer_http(listener, &stop))
    };
    let request = b"GET /health HTTP/1.0\r\nHost: localhost\r\n\r\n";
    // The answer ends at the service's close: the read above ends, it does not time out.
    assert_eq!(ask(address, request, false), HTTP_ANSWER);
    assert_eq!(ask(address, request, true), HTTP_ANSWER);
    // A client that half-closes before its head's blank line is answered at its close.
    assert_eq!(ask(address, b"GET / HTTP/1.0\r\n", true), HTTP_ANSWER);
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    serving.join().unwrap().unwrap();
}
