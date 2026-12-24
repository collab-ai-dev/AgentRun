use bytes::Bytes;
use http_body_util::{BodyExt, Empty};

use super::*;
use crate::body::BodySlot;

fn request(uri: &str) -> Request<LentBody> {
    let body = Empty::<Bytes>::new()
        .map_err(|never| match never {})
        .boxed_unsync();
    let mut request = Request::new(BodySlot::new(body).lend());
    *request.uri_mut() = uri.parse().unwrap();
    request
}

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

#[tokio::test]
async fn a_refused_connection_of_a_cleartext_owner_is_a_dial_of_its_own() {
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let clients = OwnerClients::new(None, Duration::from_secs(1));
    let sent = clients
        .send(&origin, &sandbox(), request(&format!("{origin}/")))
        .await;
    assert!(
        matches!(sent, Sent::NeverConnected { dialed: true, .. }),
        "{sent:?}"
    );
    // Without an identity nothing can be tried, and another try cannot help.
    let sent = clients
        .send(
            "https://127.0.0.1:1",
            &sandbox(),
            request("https://127.0.0.1:1/"),
        )
        .await;
    assert!(
        matches!(sent, Sent::NeverConnected { dialed: true, .. }),
        "{sent:?}"
    );
}
