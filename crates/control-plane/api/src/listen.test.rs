use std::net::SocketAddr;

use agentrun_tls::{ListenerMode, ListenerSettings, PeerCertificates, Transport};
use axum::Extension;
use axum::body::Bytes;
use axum::routing::get;
use futures_util::{StreamExt as _, stream};
use http_body_util::Empty;
use hyper_util::client::legacy::Client;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio::task::JoinHandle;

use super::*;

/// How long a handler of `/slow` takes.
const SLOW: Duration = Duration::from_secs(300);

struct Served {
    address: SocketAddr,
    stop: Stop,
    serving: JoinHandle<io::Result<()>>,
    /// Told when the work or the answer of a request is dropped.
    dropped: CancellationToken,
    _still: std::sync::mpsc::Sender<()>,
}

/// Lets what was sent arrive, in no time of the clock.
async fn arrives() {
    tokio::task::spawn_blocking(|| std::thread::sleep(Duration::from_millis(5)))
        .await
        .unwrap();
}

/// Moves the clock by `time`, in steps that leave a ping the time to be answered.
async fn pass(time: Duration) {
    let step = Duration::from_secs(1);
    let mut left = time;
    while !left.is_zero() {
        let next = left.min(step);
        tokio::time::advance(next).await;
        arrives().await;
        left -= next;
    }
}

/// Serves on a loopback port, with a clock that only [`pass`] moves.
async fn served(connections: usize, per_address: usize) -> Served {
    // A paused clock jumps to its next timer whenever no task can run, and bytes on their way to a
    // socket are no task. It stays where it is while a blocking task runs.
    let (still, ended) = std::sync::mpsc::channel::<()>();
    tokio::task::spawn_blocking(move || ended.recv());
    let dropped = CancellationToken::new();
    let (work, answer) = (dropped.clone(), dropped.clone());
    let router = Router::new()
        .route("/", get(|| async { "here" }))
        .route(
            "/peer",
            get(|Extension(peer): Extension<HopPeer>| async move {
                assert_eq!(peer.transport, Transport::Cleartext);
                peer.address.to_string()
            }),
        )
        .route(
            "/slow",
            get(|| async {
                tokio::time::sleep(SLOW).await;
                "late"
            }),
        )
        .route(
            "/never",
            get(|| async move {
                let _guard = work.drop_guard();
                std::future::pending::<&str>().await
            }),
        )
        .route(
            "/endless",
            get(|| async move {
                let chunk = Bytes::from(vec![0_u8; 1 << 20]);
                let guard = answer.drop_guard();
                Body::from_stream(stream::repeat(chunk).map(move |chunk| {
                    let _ = &guard;
                    Ok::<_, Infallible>(chunk)
                }))
            }),
        );
    let listener = HopListener::bind(
        "127.0.0.1:0".parse().unwrap(),
        ListenerSettings::new(
            ListenerMode::LoopbackCleartext,
            PeerCertificates::WherePresented,
        ),
        None,
    )
    .await
    .unwrap();
    let address = axum::serve::Listener::local_addr(&listener)
        .unwrap()
        .address;
    let stop = Stop::default();
    let bounds = ConnectionBounds {
        connections,
        per_address,
    };
    let serving = tokio::spawn(serve(listener, router, bounds, stop.clone()));
    Served {
        address,
        stop,
        serving,
        dropped,
        _still: still,
    }
}

impl Served {
    async fn connect(&self) -> TcpStream {
        let client = TcpStream::connect(self.address).await.unwrap();
        arrives().await;
        client
    }

    async fn asked(&self, path: &str) -> TcpStream {
        let mut client = self.connect().await;
        ask(&mut client, path).await;
        client
    }
}

async fn send(client: &mut TcpStream, bytes: &str) {
    client.write_all(bytes.as_bytes()).await.unwrap();
    arrives().await;
}

async fn ask(client: &mut TcpStream, path: &str) {
    send(
        client,
        &format!("GET {path} HTTP/1.1\r\nhost: here\r\n\r\n"),
    )
    .await;
}

/// One answer with a short body.
async fn answer(client: &mut TcpStream) -> String {
    let mut read = vec![0; 4_096];
    let mut held = 0;
    loop {
        let more = client.read(&mut read[held..]).await.unwrap();
        assert!(more > 0, "the connection ended before its answer");
        held += more;
        let text = String::from_utf8_lossy(&read[..held]);
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            continue;
        };
        let length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "))
            .map(|length| length.parse::<usize>().unwrap());
        if length == Some(body.len()) {
            return text.into_owned();
        }
    }
}

/// Reads until the server closes the connection.
async fn closed(client: &mut TcpStream) -> Vec<u8> {
    let mut rest = Vec::new();
    // A reset closes it too.
    let _ = client.read_to_end(&mut rest).await;
    rest
}

/// Whether the connection stands and nothing came on it.
fn is_open(client: &TcpStream) -> bool {
    let end = client.try_read(&mut [0; 1]);
    end.is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
}

/// `client` is open until `bound` has passed, and closed without a word then.
async fn closes_at(client: &mut TcpStream, bound: Duration) {
    pass(bound - Duration::from_secs(1)).await;
    assert!(is_open(client), "closed before {bound:?}");
    pass(Duration::from_secs(1)).await;
    assert!(closed(client).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_head_that_never_ends_is_cut_at_its_bound() {
    let served = served(8, 0).await;
    let mut client = served.connect().await;
    // One line in a while: the bound is for the whole head.
    for line in ["GET / HTTP/1.1\r\n", "host: here\r\n", "x-a: b\r\n"] {
        send(&mut client, line).await;
        pass(HEAD / 5).await;
    }
    closes_at(&mut client, HEAD - HEAD * 3 / 5).await;

    // The second head of a connection has the same bound.
    let mut client = served.asked("/").await;
    assert!(answer(&mut client).await.ends_with("here"));
    pass(IDLE / 2).await;
    send(&mut client, "GET / HT").await;
    closes_at(&mut client, HEAD).await;
}

#[tokio::test(start_paused = true)]
async fn a_head_past_the_largest_is_refused() {
    let served = served(8, 0).await;
    let mut client = served.connect().await;
    // As much as the server takes, and no end: what it left unread would reset the connection
    // before its answer is read.
    let mut head = "GET / HTTP/1.1\r\nhost: here\r\nx-a: ".to_owned();
    head.extend(std::iter::repeat_n('a', HEAD_BYTES - head.len()));
    send(&mut client, &head).await;
    let said = closed(&mut client).await;
    assert!(said.starts_with(b"HTTP/1.1 431 "), "{said:?}");
}

#[tokio::test(start_paused = true)]
async fn a_connection_without_a_request_ends_and_one_with_a_request_stays() {
    let served = served(8, 0).await;
    let mut silent = served.connect().await;
    closes_at(&mut silent, IDLE).await;

    let mut client = served.asked("/").await;
    assert!(answer(&mut client).await.ends_with("here"));
    closes_at(&mut client, IDLE).await;

    // The wait of a request is no idle time.
    let mut client = served.asked("/slow").await;
    pass(SLOW).await;
    assert!(answer(&mut client).await.ends_with("late"));
    ask(&mut client, "/").await;
    assert!(answer(&mut client).await.ends_with("here"));
}

#[tokio::test(start_paused = true)]
async fn an_answer_nobody_takes_is_dropped() {
    let served = served(8, 0).await;
    let _client = served.asked("/endless").await;
    let since = Instant::now();
    while !served.dropped.is_cancelled() {
        pass(Duration::from_secs(1)).await;
    }
    let elapsed = since.elapsed();
    // The sockets take some of it first.
    assert!((STUCK..STUCK * 2).contains(&elapsed), "{elapsed:?}");
}

#[tokio::test(start_paused = true)]
async fn a_client_that_leaves_ends_its_request() {
    let served = served(8, 0).await;
    let client = served.asked("/never").await;
    assert!(!served.dropped.is_cancelled());
    drop(client);
    served.dropped.cancelled().await;
}

#[tokio::test(start_paused = true)]
async fn a_connection_past_the_bound_waits_for_one_to_end() {
    let served = served(2, 0).await;
    let mut held = Vec::new();
    for _ in 0..2 {
        let mut client = served.asked("/").await;
        answer(&mut client).await;
        held.push(client);
    }
    let mut next = served.asked("/").await;
    pass(Duration::from_secs(5)).await;
    assert!(is_open(&next), "the third connection was served");
    held.pop();
    assert!(answer(&mut next).await.ends_with("here"));
    // A stop does not wait for a place.
    let _waiting = served.asked("/").await;
    served.stop.finish.cancel();
    served.serving.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn one_client_address_has_a_bound_of_its_own() {
    let served = served(8, 1).await;
    let mut first = served.asked("/").await;
    answer(&mut first).await;
    let mut second = served.connect().await;
    assert!(closed(&mut second).await.is_empty());
    drop(first);
    let mut third = loop {
        let mut third = served.connect().await;
        // Its end is on its way to the server.
        if is_open(&third) {
            ask(&mut third, "/").await;
            break third;
        }
    };
    assert!(answer(&mut third).await.ends_with("here"));
}

#[test]
fn a_client_is_an_ipv4_address_or_an_ipv6_network() {
    let client = |address: &str| client_of(address.parse().unwrap()).to_string();
    assert_eq!(client("192.0.2.7"), "192.0.2.7");
    assert_eq!(client("::ffff:192.0.2.7"), "192.0.2.7");
    assert_eq!(client("2001:db8:1:2:3:4:5:6"), "2001:db8:1:2::");
}

#[tokio::test(start_paused = true)]
async fn a_request_carries_what_the_transport_knows_of_its_peer() {
    let served = served(8, 0).await;
    let mut client = served.asked("/peer").await;
    let address = client.local_addr().unwrap().to_string();
    assert!(answer(&mut client).await.ends_with(&address));
}

#[tokio::test(start_paused = true)]
async fn a_stop_finishes_what_is_open_and_accepts_nothing() {
    let served = served(8, 0).await;
    let mut slow = served.asked("/slow").await;
    let mut kept = served.asked("/").await;
    assert!(!answer(&mut kept).await.contains("connection: close"));

    // A replica that leaves tells its HTTP/1 clients to go elsewhere, and still serves.
    served.stop.leaving.cancel();
    ask(&mut kept, "/").await;
    assert!(answer(&mut kept).await.contains("connection: close"));
    let mut fresh = served.asked("/").await;
    assert!(answer(&mut fresh).await.ends_with("here"));
    let mut idle = served.connect().await;

    served.stop.finish.cancel();
    assert!(closed(&mut idle).await.is_empty());
    assert!(TcpStream::connect(served.address).await.is_err());
    assert!(is_open(&slow) && !served.serving.is_finished());
    pass(SLOW).await;
    assert!(answer(&mut slow).await.ends_with("late"));
    served.serving.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_cut_drops_the_requests_that_still_run() {
    let served = served(8, 0).await;
    let mut client = served.asked("/never").await;
    served.stop.finish.cancel();
    pass(Duration::from_secs(60)).await;
    assert!(!served.dropped.is_cancelled());
    served.stop.cut.cancel();
    served.serving.await.unwrap().unwrap();
    assert!(served.dropped.is_cancelled());
    assert!(closed(&mut client).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn http2_shares_one_connection_and_ends_with_its_requests() {
    // One connection is all there may be: both requests are on it.
    let served = served(1, 0).await;
    let client: Client<_, Empty<Bytes>> = Client::builder(TokioExecutor::new())
        .http2_only(true)
        .build_http();
    let get = |path: &str| {
        let uri = format!("http://{}{path}", served.address);
        client.get(uri.parse().unwrap())
    };
    let slow = tokio::spawn(get("/slow"));
    let quick = get("/").await.unwrap();
    assert_eq!(quick.version(), Version::HTTP_2);
    assert!(!quick.headers().contains_key(header::CONNECTION));
    served.stop.leaving.cancel();
    served.stop.finish.cancel();
    // The request that was open before the stop is answered over it, however long it takes: the
    // connection lives by its pings.
    pass(SLOW).await;
    assert_eq!(slow.await.unwrap().unwrap().status(), 200);
    served.serving.await.unwrap().unwrap();
}

/// A client that sends its whole body before it reads gets the refusal, and not a reset.
#[tokio::test(start_paused = true)]
async fn a_refusal_before_the_body_was_read_reaches_the_client() {
    let served = served(8, 8).await;
    let body = vec![7_u8; 1 << 20];
    for _ in 0..20 {
        let mut client = served.connect().await;
        send(
            &mut client,
            "POST /nowhere HTTP/1.1\r\nhost: here\r\ncontent-length: 1048576\r\n\r\n",
        )
        .await;
        client.write_all(&body).await.unwrap();
        let answer = closed(&mut client).await;
        assert!(answer.starts_with(b"HTTP/1.1 404"), "{answer:?}");
    }
}
