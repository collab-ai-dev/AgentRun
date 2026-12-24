//! The public path through both of its hops: a client, the public ingress, a node's owner
//! ingress and a guest port. Each hop's own tests stand a fake in for the other hop, so a rule
//! that both sides read differently shows only here.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod hop;

use futures_util::{FutureExt, SinkExt, StreamExt};
use hop::{public_path, target};
use tokio::io::DuplexStream;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

/// A guest's WebSocket server: it takes the subprotocol `chat` when offered and echoes.
fn echo_websocket(stream: DuplexStream) -> futures_util::future::BoxFuture<'static, ()> {
    async move {
        #[allow(clippy::result_large_err)]
        let choose = |request: &Request, mut response: Response| {
            if request
                .headers()
                .get("sec-websocket-protocol")
                .is_some_and(|offered| offered.to_str().unwrap_or_default().contains("chat"))
            {
                response
                    .headers_mut()
                    .insert("sec-websocket-protocol", "chat".parse().unwrap());
            }
            Ok(response)
        };
        let Ok(mut socket) = tokio_tungstenite::accept_hdr_async(stream, choose).await else {
            return;
        };
        while let Some(Ok(message)) = socket.next().await {
            if (message.is_text() || message.is_binary()) && socket.send(message).await.is_err() {
                break;
            }
        }
    }
    .boxed()
}

/// A client that checks the accept value, as a browser does, exchanges 1,000 messages in order.
async fn a_websocket_opens_and_keeps_its_order(tls: bool) {
    let path = public_path(echo_websocket, tls).await;
    let mut request = format!("ws://{}{}", path.address, target("/ws"))
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("sec-websocket-protocol", "chat, other".parse().unwrap());
    let stream = TcpStream::connect(path.address).await.unwrap();
    let (socket, response) = tokio_tungstenite::client_async(request, stream)
        .await
        .expect("the client accepts the handshake");
    assert_eq!(response.headers()["sec-websocket-protocol"], "chat");
    let (mut send, mut receive) = socket.split();
    let sending = tokio::spawn(async move {
        for n in 0..1_000u32 {
            send.send(Message::text(n.to_string())).await.unwrap();
        }
        send
    });
    for n in 0..1_000u32 {
        let echoed = receive.next().await.unwrap().unwrap();
        assert_eq!(echoed.into_text().unwrap().as_str(), n.to_string());
    }
    drop(sending.await.unwrap());
}

#[tokio::test]
async fn a_websocket_opens_through_a_tls_owner() {
    a_websocket_opens_and_keeps_its_order(true).await;
}

#[tokio::test]
async fn a_websocket_opens_through_a_cleartext_owner() {
    a_websocket_opens_and_keeps_its_order(false).await;
}
