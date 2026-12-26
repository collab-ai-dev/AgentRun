//! A guest's plain HTTP server, seen through both hops: the client gets the same over either
//! transport, and a neighbour's standing streams do not stop anybody.

use std::convert::Infallible;
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures_util::FutureExt;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::TcpStream;

use super::cell::{self, PublicPath, SANDBOXES, neighbour, target_of};
use super::{public_path, target};

const PIECE: usize = 16 * 1024;

fn whole(status: u16, text: &'static str) -> Response<BoxBody<Bytes, Infallible>> {
    let mut response = Response::new(Full::new(Bytes::from_static(text.as_bytes())).boxed());
    *response.status_mut() = StatusCode::from_u16(status).unwrap();
    response
}

/// A guest whose path says how it answers.
fn guest(stream: DuplexStream) -> futures_util::future::BoxFuture<'static, ()> {
    async move {
        let service = hyper::service::service_fn(|request: Request<Incoming>| async move {
            let path = request.uri().path().to_owned();
            Ok::<_, Infallible>(match path.as_str() {
                "/page" => whole(200, "use a WebSocket client"),
                "/other" => whole(426, "another protocol"),
                "/spoof" => {
                    let mut response = whole(203, "a guest's own");
                    let headers = response.headers_mut();
                    headers.insert("x-agentrun-not-switched", "418".parse().unwrap());
                    headers.insert("x-agentrun-owner-not-here", "1".parse().unwrap());
                    response
                }
                // Holds the request's body and never reads it.
                "/still" => {
                    let _body = request.into_body();
                    std::future::pending().await
                }
                "/flood" => {
                    let (mut sender, body) = http_body_util::channel::Channel::new(1);
                    tokio::spawn(async move {
                        while sender.send_data(Bytes::from(vec![0; PIECE])).await.is_ok() {}
                    });
                    Response::new(body.boxed())
                }
                // As many `x-many` headers as the path says, with values of as many bytes.
                many if many.starts_with("/heads/") => {
                    let mut sizes = many.split('/').skip(2).map(|n| n.parse().unwrap());
                    let (headers, bytes) = (sizes.next().unwrap(), sizes.next().unwrap());
                    let seen = request.headers().get_all("x-many").iter();
                    let seen: Vec<usize> = seen.map(|value| value.len()).collect();
                    let mut response = whole(200, "");
                    let map = response.headers_mut();
                    map.insert("x-seen", seen.len().into());
                    map.insert("x-seen-bytes", seen.iter().sum::<usize>().into());
                    for _ in 0..headers {
                        map.append("x-many", "v".repeat(bytes).parse().unwrap());
                    }
                    response
                }
                _ => {
                    let body = request.into_body().collect().await;
                    let body = body.map(|body| body.to_bytes()).unwrap_or_default();
                    Response::new(Full::new(body).boxed())
                }
            })
        });
        let _ = hyper::server::conn::http1::Builder::new()
            .max_headers(1_024)
            .serve_connection(TokioIo::new(stream), service)
            .await;
    }
    .boxed()
}

/// The status and the body of the answer to `head`, and its head in lower case.
async fn answer(path: &PublicPath, rest: &str, lines: &str) -> (String, String, String) {
    let mut client = TcpStream::connect(path.address).await.unwrap();
    let request = format!("GET {} HTTP/1.1\r\nHost: app\r\n{lines}\r\n", target(rest));
    client.write_all(request.as_bytes()).await.unwrap();
    // The connection may stay open after the answer: what came within the time is the answer.
    let mut answer = Vec::new();
    let reading = async { while matches!(client.read_buf(&mut answer).await, Ok(1..)) {} };
    let _ = tokio::time::timeout(Duration::from_secs(1), reading).await;
    let answer = String::from_utf8(answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().to_owned();
    // A body of unknown length arrives in pieces with their sizes.
    let body = body.lines().find(|line| line.contains(' ')).unwrap_or("");
    (status, body.to_owned(), head.to_ascii_lowercase())
}

const HANDSHAKE: &str = "Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n";

/// A guest may answer a WebSocket's handshake with a page. Over HTTP/2 the hop asks with a
/// CONNECT, whose success says that the tunnel is open; the client must not see the difference.
#[tokio::test]
async fn a_guests_answer_is_the_same_over_either_transport() {
    let (clear, tls) = (
        public_path(guest, false).await,
        public_path(guest, true).await,
    );
    let plain = "Connection: close\r\n";
    for (rest, lines, status, body) in [
        ("/page", HANDSHAKE, "200", "use a WebSocket client"),
        ("/other", HANDSHAKE, "426", "another protocol"),
        ("/spoof", HANDSHAKE, "203", "a guest's own"),
        ("/spoof", plain, "203", "a guest's own"),
        ("/page", plain, "200", "use a WebSocket client"),
    ] {
        for path in [&clear, &tls] {
            let got = answer(path, rest, lines).await;
            assert_eq!((got.0.as_str(), got.1.as_str()), (status, body), "{rest}");
            // The request's ID is the platform's one word to a client.
            let platform = got.2.lines().filter(|line| line.starts_with("x-agentrun-"));
            let platform: Vec<_> = platform
                .map(|line| line.split(':').next().unwrap())
                .collect();
            assert_eq!(platform, ["x-agentrun-request-id"], "{}", got.2);
        }
    }
}

/// A server that states a length and sends pieces. The HTTP library drops the length of such an
/// answer; neither hop looks for it again.
fn two_lengths(mut stream: DuplexStream) -> futures_util::future::BoxFuture<'static, ()> {
    async move {
        let mut head = [0; 4096];
        let _ = stream.read(&mut head).await;
        let answer = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 4\r\n\r\n9\r\nall of it\r\n0\r\n\r\n";
        let _ = stream.write_all(answer.as_bytes()).await;
        let _ = stream.read(&mut head).await;
    }
    .boxed()
}

#[tokio::test]
async fn a_wrong_length_beside_pieces_cuts_no_answer() {
    for tls in [false, true] {
        let path = public_path(two_lengths, tls).await;
        let (status, body, head) = answer(&path, "/", "Connection: close\r\n").await;
        assert_eq!((status.as_str(), body.as_str()), ("200", "all of it"));
        assert!(!head.contains("content-length: 4"), "{head}");
    }
}

/// Every hop takes what the first one admits: a head that passes a cleartext owner passes a TLS
/// one, and one that is too large is refused with a reason, not with a library's empty answer.
#[tokio::test]
async fn a_head_passes_every_hop_or_none() {
    let (clear, tls) = (
        public_path(guest, false).await,
        public_path(guest, true).await,
    );
    let many = |headers: usize, bytes: usize| {
        let line = format!("x-many: {}\r\n", "v".repeat(bytes));
        format!("{}Connection: close\r\n", line.repeat(headers))
    };
    for path in [&clear, &tls] {
        for (headers, bytes) in [(200, 10), (250, 200), (1, 40_000), (150, 400), (0, 0)] {
            let (status, _, head) = answer(path, "/heads/1/1", &many(headers, bytes)).await;
            assert_eq!(status, "200", "{headers} headers of {bytes} bytes");
            assert!(head.contains(&format!("x-seen: {headers}\r\n")), "{head}");
            let seen = format!("x-seen-bytes: {}\r\n", headers * bytes);
            assert!(head.contains(&seen), "{head}");
            // The same head as an answer.
            let rest = format!("/heads/{headers}/{bytes}");
            let (status, _, head) = answer(path, &rest, "Connection: close\r\n").await;
            assert_eq!(
                status, "200",
                "an answer of {headers} headers of {bytes} bytes"
            );
            assert_eq!(head.matches("\r\nx-many: ").count(), headers);
        }
        let (status, body, _) = answer(path, "/heads/1/1", &many(256, 1)).await;
        assert_eq!(status, "400");
        assert!(body.contains("more than 256 headers"), "{body}");
        for rest in ["/heads/260/1", "/heads/130/500", "/heads/3/40000"] {
            let (status, body, _) = answer(path, rest, "Connection: close\r\n").await;
            assert_eq!(status, "504", "{rest}");
            assert!(body.contains("guest head too large"), "{rest}: {body}");
        }
    }
}

/// Sends pieces until the path takes no more, and gives the open connection back.
async fn stalled_upload(path: &PublicPath) -> TcpStream {
    let mut client = TcpStream::connect(path.address).await.unwrap();
    let request = format!(
        "POST {} HTTP/1.1\r\nHost: app\r\nContent-Length: 1000000000\r\n\r\n",
        target("/still")
    );
    client.write_all(request.as_bytes()).await.unwrap();
    let piece = vec![0; PIECE];
    let fill = async { while client.write_all(&piece).await.is_ok() {} };
    let _ = tokio::time::timeout(Duration::from_millis(700), fill).await;
    client
}

/// Begins an answer without an end and reads only the first of it.
async fn stalled_download(path: &PublicPath) -> TcpStream {
    let mut client = TcpStream::connect(path.address).await.unwrap();
    let request = format!("GET {} HTTP/1.1\r\nHost: app\r\n\r\n", target("/flood"));
    client.write_all(request.as_bytes()).await.unwrap();
    client.read_exact(&mut [0; PIECE]).await.unwrap();
    client
}

/// Sends 256 KiB to a neighbour's guest and reads them back.
async fn echo(path: &PublicPath, n: u128) {
    let mut client = TcpStream::connect(path.address).await.unwrap();
    let body = vec![b'e'; 256 * 1024];
    let request = format!(
        "POST {} HTTP/1.1\r\nHost: app\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        target_of(&neighbour(n).unwrap(), "/echo").unwrap(),
        body.len()
    );
    client.write_all(request.as_bytes()).await.unwrap();
    client.write_all(&body).await.unwrap();
    let mut answer = Vec::new();
    client.read_to_end(&mut answer).await.unwrap();
    let head = String::from_utf8_lossy(&answer[..answer.len().min(1_024)]);
    assert!(head.starts_with("HTTP/1.1 200"), "neighbour {n}: {head}");
    assert!(answer.ends_with(&body), "neighbour {n}: {}", answer.len());
}

/// The sandboxes of a node share a few connections. One whose streams stand still, up and down,
/// must not stop a stream of another: all the neighbours together, some of which share its
/// connection, move their bytes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn standing_streams_of_one_sandbox_stop_no_other() {
    let path = public_path(guest, true).await;
    assert_eq!(neighbour(0).unwrap(), cell::sandbox().unwrap());
    let uploads = futures_util::future::join_all((0..4).map(|_| stalled_upload(&path))).await;
    let downloads = futures_util::future::join_all((0..4).map(|_| stalled_download(&path))).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let started = Instant::now();
    let others = futures_util::future::join_all((1..SANDBOXES).map(|n| echo(&path, n)));
    tokio::time::timeout(Duration::from_secs(20), others)
        .await
        .expect("no neighbour waits for the standing streams");
    println!("{} neighbours: {:?}", SANDBOXES - 1, started.elapsed());
    drop((uploads, downloads));
}
