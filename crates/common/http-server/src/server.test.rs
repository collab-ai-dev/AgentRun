use std::net::SocketAddr;

use axum::Extension;
use axum::routing::get;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;

const SECOND: Duration = Duration::from_secs(1);

fn bounds() -> ServeBounds {
    ServeBounds {
        connections: 8,
        head: Duration::from_millis(300),
        head_bytes: 16 * 1024,
        idle: Duration::from_millis(900),
        stuck: Duration::from_millis(600),
    }
}

async fn start(bounds: ServeBounds) -> (SocketAddr, Stop, tokio::task::JoinHandle<()>) {
    let router = Router::new()
        .route(
            "/",
            get(|Extension(peer): Extension<SocketAddr>| async move { peer.ip().to_string() }),
        )
        .route("/large", get(|| async { vec![b'x'; 32 << 20] }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let stop = Stop::default();
    let serving = tokio::spawn(serve(
        listener,
        router,
        bounds,
        stop.clone(),
        |peer: &SocketAddr, extensions: &mut Extensions| {
            extensions.insert(*peer);
        },
    ));
    (address, stop, serving)
}

/// What a peer that sent `first` reads until its connection ends, and after how long it does.
async fn until_closed(address: SocketAddr, first: &[u8]) -> (String, Duration) {
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(first).await.unwrap();
    let began = Instant::now();
    let mut answer = Vec::new();
    let reading = tokio::time::timeout(5 * SECOND, stream.read_to_end(&mut answer));
    let _ = reading.await.expect("the connection ends");
    (
        String::from_utf8_lossy(&answer).into_owned(),
        began.elapsed(),
    )
}

#[tokio::test]
async fn a_slow_head_is_cut_and_a_kept_connection_lives_until_it_is_idle_for_long() {
    let (address, _stop, _serving) = start(bounds()).await;
    let (answer, took) = until_closed(address, b"GET / HTT").await;
    assert_eq!(answer, "");
    assert!(took < Duration::from_millis(800), "{took:?}");

    let (answer, took) = until_closed(address, b"GET / HTTP/1.1\r\nhost: a\r\n\r\n").await;
    assert!(answer.ends_with("127.0.0.1"), "{answer}");
    assert!(took >= Duration::from_millis(850), "{took:?}");

    // A new head after a pause has its own time.
    let mut stream = TcpStream::connect(address).await.unwrap();
    for _ in 0..3 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        stream
            .write_all(b"GET / HTTP/1.1\r\nhost: a\r\n\r\n")
            .await
            .unwrap();
        let mut answer = vec![0; 512];
        let read = stream.read(&mut answer).await.unwrap();
        assert!(answer[..read].starts_with(b"HTTP/1.1 200"));
    }
}

#[tokio::test]
async fn a_client_that_takes_nothing_is_cut_and_one_that_is_slow_is_not() {
    let (address, _stop, _serving) = start(bounds()).await;
    let request = b"GET /large HTTP/1.1\r\nhost: a\r\n\r\n";
    let mut stuck = TcpStream::connect(address).await.unwrap();
    stuck.write_all(request).await.unwrap();
    let mut slow = TcpStream::connect(address).await.unwrap();
    slow.write_all(request).await.unwrap();
    let mut read = 0;
    let mut part = vec![0; 2 << 20];
    for _ in 0..12 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let mut taken = 0;
        while taken < part.len() {
            match slow.read(&mut part[taken..]).await.unwrap() {
                0 => panic!("a client that reads is cut after {read} bytes"),
                more => taken += more,
            }
        }
        read += taken;
    }
    let mut rest = Vec::new();
    let ended = stuck.read_to_end(&mut rest).await;
    assert!(ended.is_err() || rest.len() < 32 << 20);
}

#[tokio::test]
async fn a_connection_past_the_bound_waits_until_one_ends() {
    let mut bounds = bounds();
    (bounds.connections, bounds.idle) = (2, 60 * SECOND);
    let (address, _stop, _serving) = start(bounds).await;
    let first = TcpStream::connect(address).await.unwrap();
    let _second = TcpStream::connect(address).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut third = TcpStream::connect(address).await.unwrap();
    third
        .write_all(b"GET / HTTP/1.1\r\nhost: a\r\n\r\n")
        .await
        .unwrap();
    let mut answer = [0; 12];
    let early = tokio::time::timeout(Duration::from_millis(200), third.read_exact(&mut answer));
    assert!(early.await.is_err());
    drop(first);
    let late = tokio::time::timeout(5 * SECOND, third.read_exact(&mut answer)).await;
    late.unwrap().unwrap();
    assert_eq!(&answer, b"HTTP/1.1 200");
}

#[tokio::test]
async fn a_stop_lets_an_answer_end_and_its_second_step_cuts_the_rest() {
    let mut bounds = bounds();
    (bounds.idle, bounds.stuck) = (60 * SECOND, 60 * SECOND);
    let (address, stop, serving) = start(bounds).await;
    let request = b"GET /large HTTP/1.1\r\nhost: a\r\n\r\n";
    let mut idle = TcpStream::connect(address).await.unwrap();
    let mut whole = TcpStream::connect(address).await.unwrap();
    whole.write_all(request).await.unwrap();
    let mut never = TcpStream::connect(address).await.unwrap();
    never.write_all(request).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;

    stop.finish.cancel();
    let mut rest = Vec::new();
    assert_eq!(idle.read_to_end(&mut rest).await.unwrap(), 0);
    whole.read_to_end(&mut rest).await.unwrap();
    assert!(rest.len() > 32 << 20, "the answer is whole: {}", rest.len());
    assert!(TcpStream::connect(address).await.is_err());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!serving.is_finished(), "one client still reads");
    stop.cut.cancel();
    tokio::time::timeout(SECOND, serving)
        .await
        .unwrap()
        .unwrap();
}

/// A client that sends its whole body before it reads gets the answer, and not a reset.
#[tokio::test]
async fn an_answer_before_the_body_was_read_reaches_the_client() {
    let (address, _stop, _serving) = start(bounds()).await;
    let mut request =
        b"POST /nowhere HTTP/1.1\r\nhost: a\r\ncontent-length: 1048576\r\n\r\n".to_vec();
    request.resize(request.len() + (1 << 20), 7);
    for _ in 0..20 {
        let (answer, _) = until_closed(address, &request).await;
        assert!(answer.starts_with("HTTP/1.1 404"), "{answer}");
    }
}
