use bytes::Bytes;
use http::Request;
use http_body_util::Empty;
use hyper_util::rt::{TokioExecutor, TokioIo};

use super::*;

/// What one accepted request and its connection end with when the serving end does `end` with the
/// connection and the request's stream.
async fn failed_by<F>(end: F) -> (hyper::Error, Option<hyper::Error>)
where
    F: FnOnce(
            &mut h2::server::Connection<tokio::io::DuplexStream, Bytes>,
            &mut h2::server::SendResponse<Bytes>,
        ) + Send
        + 'static,
{
    let (client, server) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move {
        let mut connection = h2::server::handshake(server).await.unwrap();
        let (_request, mut answer) = connection.accept().await.unwrap().unwrap();
        end(&mut connection, &mut answer);
        while connection.accept().await.is_some() {}
    });
    let (mut sender, driver) =
        hyper::client::conn::http2::handshake(TokioExecutor::new(), TokioIo::new(client))
            .await
            .unwrap();
    let driver = tokio::spawn(driver);
    let request = Request::builder()
        .uri("http://owner/")
        .body(Empty::<Bytes>::new())
        .unwrap();
    let failed = sender.send_request(request).await.unwrap_err();
    drop(sender);
    (failed, driver.await.unwrap().err())
}

#[tokio::test]
async fn the_reason_a_peer_ended_a_connection_with_is_told() {
    for (reason, end) in [
        (Reason::ENHANCE_YOUR_CALM, SharedEnd::EnhanceYourCalm),
        (Reason::FLOW_CONTROL_ERROR, SharedEnd::Protocol),
        (Reason::INTERNAL_ERROR, SharedEnd::Other),
    ] {
        let (request, connection) =
            failed_by(move |connection, _| connection.abrupt_shutdown(reason)).await;
        // The peer had accepted the request: it only sees that the connection is gone.
        assert_eq!(SharedEnd::of(&request), Some(SharedEnd::Broken));
        let connection = connection.unwrap();
        assert_eq!(SharedEnd::of(&connection), Some(end));
        let wrapped = std::io::Error::other(connection);
        assert_eq!(SharedEnd::of(&wrapped), Some(end));
    }
}

#[tokio::test]
async fn the_reset_of_one_stream_is_no_end_of_its_connection() {
    let (request, _) = failed_by(|_, answer| answer.send_reset(Reason::REFUSED_STREAM)).await;
    assert_eq!(SharedEnd::of(&request), None);
    assert_eq!(SharedEnd::of(&std::fmt::Error), None);
}
