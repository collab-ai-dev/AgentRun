use super::*;

#[tokio::test]
async fn an_accepted_socket_asks_after_a_quiet_client() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let _client = TcpStream::connect(address).await.unwrap();
    let (stream, _) = listener.accept().await.unwrap();
    prepare(&stream).unwrap();
    assert!(stream.nodelay().unwrap());
    let socket = SockRef::from(&stream);
    assert!(socket.keepalive().unwrap());
    assert_eq!(socket.tcp_keepalive_time().unwrap(), CLIENT_KEEPALIVE_IDLE);
    assert_eq!(
        socket.tcp_keepalive_interval().unwrap(),
        CLIENT_KEEPALIVE_INTERVAL
    );
    assert_eq!(
        socket.tcp_keepalive_retries().unwrap(),
        CLIENT_KEEPALIVE_PROBES
    );
}

/// Twice what a listener queues that asks for nothing. Linux alone: the most that another host
/// queues is its own setting, and small.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_burst_of_clients_waits_in_the_listeners_queue() {
    const CLIENTS: usize = 300;
    let limit = std::fs::read_to_string("/proc/sys/net/core/somaxconn").unwrap();
    if limit.trim().parse::<usize>().unwrap() < CLIENTS {
        eprintln!(
            "skipped: the host queues {} connections at most",
            limit.trim()
        );
        return;
    }
    let listener = listen("127.0.0.1:0".parse().unwrap()).unwrap();
    let address = listener.local_addr().unwrap();
    // Nobody accepts: a client past the queue would wait a second for its next try.
    let mut clients = Vec::with_capacity(CLIENTS);
    for n in 0..CLIENTS {
        let connected =
            tokio::time::timeout(Duration::from_millis(900), TcpStream::connect(address));
        clients.push(
            connected
                .await
                .unwrap_or_else(|_| panic!("client {n} waits"))
                .unwrap(),
        );
    }
}
