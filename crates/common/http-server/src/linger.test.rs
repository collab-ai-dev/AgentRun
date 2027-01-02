use bytes::Bytes;
use http_body_util::{BodyExt, Empty, Full};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};

use super::*;

fn request<B>(version: Version, body: B) -> Request<B> {
    Request::builder().version(version).body(body).unwrap()
}

/// A connection whose last request has a body that nobody read, and its peer.
fn unread() -> (LingerIo<DuplexStream>, DuplexStream) {
    let unread = Unread::default();
    let _ = unread.watch(request(Version::HTTP_11, Full::new(Bytes::from("body"))));
    let (near, far) = duplex(64);
    (LingerIo::new(near, unread), far)
}

#[tokio::test]
async fn a_body_is_unread_until_its_end() {
    let unread = Unread::default();
    let body = Full::new(Bytes::from("body"));
    let watched = unread.watch(request(Version::HTTP_11, body.clone()));
    assert!(unread.is_unread());
    assert_eq!(
        watched.into_body().collect().await.unwrap().to_bytes(),
        "body"
    );
    assert!(!unread.is_unread());
    // The next request of the connection has no body.
    drop(unread.watch(request(Version::HTTP_11, body.clone())));
    assert!(unread.is_unread());
    drop(unread.watch(request(Version::HTTP_11, Empty::<Bytes>::new())));
    assert!(!unread.is_unread());
    // A stream of HTTP/2 says nothing of its connection.
    drop(unread.watch(request(Version::HTTP_2, body)));
    assert!(!unread.is_unread());
}

#[tokio::test]
async fn an_answer_before_the_end_of_a_long_body_says_that_the_connection_closes() {
    let unread = Unread::default();
    let said = |status| {
        let answer = Response::builder().status(status).body(()).unwrap();
        let answer = unread.answer(answer);
        answer.headers().get(CONNECTION).cloned()
    };
    let refused = StatusCode::PAYLOAD_TOO_LARGE;
    assert_eq!(said(refused), None, "no request came");
    let long = Full::new(Bytes::from(vec![7; WITH_ITS_HEAD as usize + 1]));
    let watched = unread.watch(request(Version::HTTP_11, long.clone()));
    assert_eq!(said(refused).unwrap(), "close");
    assert_eq!(said(StatusCode::SWITCHING_PROTOCOLS), None);
    watched.into_body().collect().await.unwrap();
    assert_eq!(said(refused), None, "the body was read");
    // The library takes a body as short as this from the connection.
    drop(unread.watch(request(Version::HTTP_11, Full::new(Bytes::from("body")))));
    assert_eq!(said(refused), None);
    drop(unread.watch(request(Version::HTTP_2, long)));
    assert_eq!(said(refused), None, "a stream ends alone");
}

#[tokio::test(start_paused = true)]
async fn a_connection_with_nothing_unread_closes_at_once() {
    let (near, _far) = duplex(64);
    let began = Instant::now();
    LingerIo::new(near, Unread::default())
        .shutdown()
        .await
        .unwrap();
    assert_eq!(began.elapsed(), Duration::ZERO);
}

#[tokio::test(start_paused = true)]
async fn what_the_peer_still_sends_is_taken_until_it_closes() {
    let (mut near, mut far) = unread();
    let peer = tokio::spawn(async move {
        // More than the pipe holds: the peer writes on only while somebody reads.
        for _ in 0..100 {
            far.write_all(&[7; 64]).await.unwrap();
        }
        let mut rest = Vec::new();
        far.read_to_end(&mut rest).await.unwrap();
        rest
    });
    near.write_all(b"answer").await.unwrap();
    near.shutdown().await.unwrap();
    assert_eq!(peer.await.unwrap(), b"answer");
}

#[tokio::test(start_paused = true)]
async fn a_peer_that_never_closes_is_waited_for_within_the_bounds() {
    let (mut near, _far) = unread();
    let began = Instant::now();
    near.shutdown().await.unwrap();
    assert!((LINGER_QUIET..LINGER_QUIET * 2).contains(&began.elapsed()));

    let (mut near, mut far) = unread();
    let peer = tokio::spawn(async move {
        while far.write_all(b"more").await.is_ok() {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });
    let began = Instant::now();
    near.shutdown().await.unwrap();
    assert!((LINGER..LINGER + LINGER_QUIET).contains(&began.elapsed()));
    drop(near);
    peer.await.unwrap();
}
