use std::net::Ipv4Addr;

use super::*;

/// A server on the loopback, and the authority that a client trusts it by.
fn server(dir: &Path) -> (Endpoint, PathBuf) {
    let own = rcgen::generate_simple_self_signed(["localhost".to_owned()]).unwrap();
    let (certificate, key) = (dir.join("peer.crt"), dir.join("peer.key"));
    std::fs::write(&certificate, own.cert.pem()).unwrap();
    std::fs::write(&key, own.signing_key.serialize_pem()).unwrap();
    let config = server_config(&certificate, &key).unwrap();
    let endpoint = Endpoint::server(config, (Ipv4Addr::LOCALHOST, 0).into()).unwrap();
    (endpoint, certificate)
}

#[tokio::test]
async fn a_client_goes_on_from_another_port() {
    let dir = tempfile::tempdir().unwrap();
    let (endpoint, authority) = server(dir.path());
    let address = endpoint.local_addr().unwrap();
    let serving = tokio::spawn(serve(endpoint.clone()));
    let config = client_config(&authority).unwrap();
    let local = (Ipv4Addr::LOCALHOST, 0).into();
    let seen = ask(local, address, config.clone(), true).await.unwrap();
    assert_eq!(seen.len(), 2);
    assert_ne!(seen[0], seen[1]);
    assert_eq!(ask(local, address, config, false).await.unwrap().len(), 1);
    endpoint.close(0u32.into(), b"");
    serving.await.unwrap();
}

#[tokio::test]
async fn a_server_of_another_authority_is_refused() {
    let (one, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (endpoint, _) = server(one.path());
    let (_, authority) = server(other.path());
    let address = endpoint.local_addr().unwrap();
    tokio::spawn(serve(endpoint));
    let config = client_config(&authority).unwrap();
    let refused = ask((Ipv4Addr::LOCALHOST, 0).into(), address, config, false).await;
    assert!(refused.unwrap_err().to_string().contains("ertificate"));
}

#[test]
fn no_two_streams_carry_the_same() {
    assert_eq!(payload(0, 0).len(), STREAM_BYTES);
    assert_ne!(payload(0, 1), payload(0, 2));
    assert_ne!(payload(0, 1), payload(1, 1));
}
