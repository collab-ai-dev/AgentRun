use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

fn fast() -> ForwardTimings {
    ForwardTimings {
        dial: Duration::from_millis(500),
        retry_every: Duration::from_millis(2),
        prelude: Duration::from_millis(500),
        exhausted: Duration::from_millis(100),
    }
}

/// A loopback port nothing listens on.
async fn closed_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    port
}

#[tokio::test]
async fn a_prelude_is_read_to_its_newline_and_the_rest_is_kept() {
    let mut input: &[u8] = b"FORWARD 22\nSSH-2.0";
    let (prelude, rest) = read_prelude(&mut input).await.unwrap();
    assert_eq!(prelude.port, 22);
    assert_eq!(rest, b"SSH-2.0");
    let long = [b'F'; 80];
    let mut input: &[u8] = &long;
    assert_eq!(
        read_prelude(&mut input).await.unwrap_err(),
        ForwardRefusal::InvalidPrelude
    );
    let mut cut: &[u8] = b"FORWARD 22";
    assert_eq!(
        read_prelude(&mut cut).await.unwrap_err(),
        ForwardRefusal::InvalidPrelude
    );
}

#[tokio::test]
async fn a_forward_answers_ok_and_copies_both_ways_with_half_close() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let guest = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut received = Vec::new();
        socket.read_to_end(&mut received).await.unwrap();
        socket.write_all(b"pong:").await.unwrap();
        socket.write_all(&received).await.unwrap();
    });
    let (mut host, agent_side) = tokio::io::duplex(4096);
    let forwarder = Forwarder::new(4, fast());
    let serving = tokio::spawn(async move { forwarder.serve(agent_side).await });
    host.write_all(format!("FORWARD {port}\nearly").as_bytes())
        .await
        .unwrap();
    let mut ok = [0u8; 3];
    host.read_exact(&mut ok).await.unwrap();
    assert_eq!(&ok, b"OK\n");
    host.write_all(b"+late").await.unwrap();
    host.shutdown().await.unwrap();
    let mut reply = Vec::new();
    host.read_to_end(&mut reply).await.unwrap();
    assert_eq!(reply, b"pong:early+late");
    guest.await.unwrap();
    serving.await.unwrap();
}

#[tokio::test]
async fn a_port_that_refuses_answers_guest_port_refused() {
    let port = closed_port().await;
    let (mut host, agent_side) = tokio::io::duplex(4096);
    let serving = tokio::spawn(async move { Forwarder::new(4, fast()).serve(agent_side).await });
    host.write_all(format!("FORWARD {port}\n").as_bytes())
        .await
        .unwrap();
    let mut reply = String::new();
    host.read_to_string(&mut reply).await.unwrap();
    assert_eq!(reply, "ERR guest_port_refused\n");
    serving.await.unwrap();
}

#[tokio::test]
async fn a_wait_dials_again_until_the_port_listens() {
    let port = closed_port().await;
    let late = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
        let (mut socket, _) = listener.accept().await.unwrap();
        socket.write_all(b"up").await.unwrap();
    });
    let stream = dial(port, Some(Duration::from_secs(5)), fast()).await;
    let mut stream = stream.unwrap();
    assert!(stream.nodelay().unwrap());
    let mut up = [0u8; 2];
    stream.read_exact(&mut up).await.unwrap();
    assert_eq!(&up, b"up");
    late.await.unwrap();
    // Without a wait, the refusal comes at once.
    let port = closed_port().await;
    assert_eq!(
        dial(port, None, fast()).await.unwrap_err(),
        ForwardRefusal::GuestPortRefused
    );
}

/// A server with a short queue that stands still for a moment: the kernel drops the first SYN of a
/// connection that found the queue full, and sends another a second later.
#[tokio::test]
async fn a_port_whose_queue_was_full_for_a_moment_is_reached() {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let listener = socket.listen(1).unwrap();
    let address = listener.local_addr().unwrap();
    let mut queued = Vec::new();
    while let Ok(stream) = timeout(Duration::from_millis(200), TcpStream::connect(address)).await {
        queued.push(stream.unwrap());
        assert!(queued.len() < 1_000, "the queue never fills");
    }
    let dialed = tokio::spawn(dial(address.port(), None, ForwardTimings::default()));
    sleep(Duration::from_millis(300)).await;
    let accepting = tokio::spawn(async move {
        let mut accepted = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            accepted.push(stream);
        }
    });
    dialed.await.unwrap().expect("the port is reached");
    accepting.abort();
}

#[tokio::test]
async fn an_invalid_prelude_is_refused() {
    let (mut host, agent_side) = tokio::io::duplex(4096);
    let serving = tokio::spawn(async move { Forwarder::new(4, fast()).serve(agent_side).await });
    host.write_all(b"CONNECT 80\n").await.unwrap();
    let mut reply = String::new();
    host.read_to_string(&mut reply).await.unwrap();
    assert_eq!(reply, "ERR invalid_prelude\n");
    serving.await.unwrap();
}

#[tokio::test]
async fn at_its_bound_the_agent_waits_for_the_prelude_then_answers_forward_exhausted() {
    let forwarder = Forwarder::new(0, fast());
    let (mut host, agent_side) = tokio::io::duplex(4096);
    let serving = tokio::spawn(async move { forwarder.serve(agent_side).await });
    host.write_all(b"FORWARD 80\n").await.unwrap();
    let mut reply = String::new();
    host.read_to_string(&mut reply).await.unwrap();
    assert_eq!(reply, "ERR forward_exhausted\n");
    serving.await.unwrap();
    // One that is told so for another reason than the bound, by the same rule.
    let forwarder = Forwarder::new(4, fast());
    let (mut host, agent_side) = tokio::io::duplex(4096);
    let refusing = tokio::spawn(async move { forwarder.refuse(agent_side).await });
    host.write_all(b"FORWARD 80\n").await.unwrap();
    let mut reply = String::new();
    host.read_to_string(&mut reply).await.unwrap();
    assert_eq!(reply, "ERR guest_port_unavailable\n");
    refusing.await.unwrap();
    // A peer that sends no prelude hears the same after the wait.
    let forwarder = Forwarder::new(0, fast());
    let (mut host, agent_side) = tokio::io::duplex(4096);
    let serving = tokio::spawn(async move { forwarder.serve(agent_side).await });
    let mut reply = String::new();
    host.read_to_string(&mut reply).await.unwrap();
    assert_eq!(reply, "ERR forward_exhausted\n");
    serving.await.unwrap();
}
