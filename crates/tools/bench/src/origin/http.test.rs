use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::*;

/// A server that answers each request on one connection with the next of `answers`.
async fn serve(answers: Vec<&'static [u8]>) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        for answer in answers {
            let mut seen = Vec::new();
            let mut chunk = [0u8; 1024];
            while !seen.windows(4).any(|window| window == b"\r\n\r\n") {
                let read = stream.read(&mut chunk).await.unwrap();
                seen.extend_from_slice(&chunk[..read]);
            }
            // The answers below are written in two pieces, as a server may.
            let (first, rest) = answer.split_at(answer.len() / 2);
            stream.write_all(first).await.unwrap();
            stream.flush().await.unwrap();
            stream.write_all(rest).await.unwrap();
        }
    });
    address
}

#[tokio::test]
async fn one_connection_carries_several_exchanges_of_either_framing() {
    let address = serve(vec![
        b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"a\": true}",
        b"HTTP/1.1 202 Accepted\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"b\"\r\n4\r\n: 1}\r\n0\r\n\r\n",
        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n",
    ])
    .await;
    let mut conn = Conn::open(address).await.unwrap();
    let first = conn.exchange("GET", "/a", Some("t"), None).await.unwrap();
    assert_eq!(
        (first.status, first.json()["a"].clone()),
        (200, Value::Bool(true))
    );
    let second = conn
        .exchange("POST", "/b", None, Some(b"{}"))
        .await
        .unwrap();
    assert_eq!(second.status, 202);
    assert_eq!(second.json()["b"], 1);
    let third = conn.exchange("DELETE", "/c", None, None).await.unwrap();
    assert!(!third.ok());
    assert!(third.body.is_empty());
}

#[tokio::test]
async fn a_closed_connection_is_no_answer() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        drop(stream);
    });
    let answer = once(address, "GET", "/x", None, None, Duration::from_secs(5)).await;
    assert!(answer.is_err());
}
