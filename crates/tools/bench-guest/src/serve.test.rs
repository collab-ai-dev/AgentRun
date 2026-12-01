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
