use std::io::{Read, Write};
use std::net::TcpListener;

use super::*;

fn pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    (client, server)
}

fn read_line(stream: &mut TcpStream) -> String {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    while stream.read(&mut byte).unwrap() == 1 {
        line.push(byte[0]);
        if byte[0] == b'\n' {
            break;
        }
    }
    String::from_utf8(line).unwrap()
}

#[test]
fn a_forward_copies_both_ways_with_half_close() {
    let guest_port = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = guest_port.local_addr().unwrap().port();
    let echo = std::thread::spawn(move || {
        let (mut socket, _) = guest_port.accept().unwrap();
        let mut received = Vec::new();
        socket.read_to_end(&mut received).unwrap();
        socket.write_all(&received).unwrap();
    });
    let (mut host, agent_side) = pair();
    let server = std::thread::spawn(move || {
        serve_forward(Arc::new(agent_side), None, Duration::from_secs(5), dial);
    });
    host.write_all(format!("FORWARD {port}\nearly bytes ").as_bytes())
        .unwrap();
    assert_eq!(read_line(&mut host), "OK\n");
    host.write_all(b"and late bytes").unwrap();
    host.shutdown(std::net::Shutdown::Write).unwrap();
    let mut echoed = String::new();
    host.read_to_string(&mut echoed).unwrap();
    assert_eq!(echoed, "early bytes and late bytes");
    echo.join().unwrap();
    server.join().unwrap();
}

#[test]
fn a_closed_port_and_a_bad_prelude_are_refused() {
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    for (prelude, reply) in [
        (format!("FORWARD {closed}\n"), "ERR guest_port_refused\n"),
        ("FORWARD 0\n".to_string(), "ERR invalid_prelude\n"),
        ("HELLO\n".to_string(), "ERR invalid_prelude\n"),
    ] {
        let (mut host, agent_side) = pair();
        let server = std::thread::spawn(move || {
            serve_forward(Arc::new(agent_side), None, Duration::from_secs(5), dial);
        });
        host.write_all(prelude.as_bytes()).unwrap();
        assert_eq!(read_line(&mut host), reply, "{prelude}");
        server.join().unwrap();
    }
}

#[test]
fn a_forward_that_is_refused_hears_why_after_its_prelude() {
    for (refusal, reply) in [
        (ForwardRefusal::ForwardExhausted, "ERR forward_exhausted\n"),
        (
            ForwardRefusal::GuestPortUnavailable,
            "ERR guest_port_unavailable\n",
        ),
    ] {
        let (mut host, agent_side) = pair();
        let server = std::thread::spawn(move || {
            let dial = |_: &ForwardPrelude| panic!("a refused forward dials nothing");
            serve_forward(
                Arc::new(agent_side),
                Some(refusal),
                Duration::from_secs(5),
                dial,
            );
        });
        host.write_all(b"FORWARD 80\n").unwrap();
        assert_eq!(read_line(&mut host), reply);
        server.join().unwrap();
    }
}

#[test]
fn a_waiting_forward_retries_a_port_that_refuses() {
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let opener = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
        let _ = listener.accept();
    });
    let prelude = ForwardPrelude {
        port,
        wait_ms: Some(5_000),
    };
    assert!(dial(&prelude).is_ok());
    opener.join().unwrap();
}
