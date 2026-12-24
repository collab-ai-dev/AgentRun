use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::Service;

use super::*;
use crate::client::{ClientSettings, OriginClient, OriginRequest};
use crate::error::Fault;

const PUBLIC: Ipv4Addr = Ipv4Addr::new(203, 0, 113, 5);

/// Answers the `n`-th question for a name with the `n`-th list, and counts the questions.
fn scripted(answers: Vec<Vec<IpAddr>>) -> (Arc<Lookup>, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&asked);
    let lookup = move |_: String| -> Found {
        let n = counted.fetch_add(1, Ordering::SeqCst);
        let found = answers[n].iter().map(|ip| SocketAddr::new(*ip, 0));
        let found: Vec<_> = found.collect();
        Box::pin(async move { Ok(found) })
    };
    (Arc::new(lookup), asked)
}

fn no_loopback() -> AddressFilter {
    AddressFilter::new(|address| !address.is_loopback())
}

#[tokio::test]
async fn a_name_that_changes_its_address_gains_nothing() {
    let (lookup, asked) = scripted(vec![vec![PUBLIC.into()], vec![Ipv4Addr::LOCALHOST.into()]]);
    let mut resolver = Resolver::over(lookup, Some(no_loopback()));
    // What was checked is what the connector is given: nobody asks for the name again.
    let found = resolver.call("kit.example".parse().unwrap()).await.unwrap();
    let found: Vec<_> = found.map(|found| found.ip()).collect();
    assert_eq!(found, [IpAddr::from(PUBLIC)]);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    let refused = resolver.call("kit.example".parse().unwrap()).await;
    let refused = refused.unwrap_err();
    assert_eq!(denied_host(refused.as_ref()), Some("kit.example"));
}

#[tokio::test]
async fn of_a_mixed_answer_only_the_admitted_addresses_are_dialled() {
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = server.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut peer, _) = server.accept().await.unwrap();
        let mut head = [0; 1024];
        let _ = peer.read(&mut head).await.unwrap();
        let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok";
        peer.write_all(answer).await.unwrap();
    });
    let only_loopback = AddressFilter::new(|address| address.is_loopback());
    let mixed = vec![PUBLIC.into(), Ipv4Addr::LOCALHOST.into()];
    let (lookup, asked) = scripted(vec![mixed]);
    let resolver = Resolver::over(lookup, Some(only_loopback.clone()));
    let client =
        OriginClient::over(ClientSettings::default(), Some(only_loopback), resolver).unwrap();
    let uri = format!("http://kit.example:{port}/x").parse().unwrap();
    let request = OriginRequest::new(http::Method::GET, uri, Duration::from_secs(5), "a kit");
    let mut answer = client.send(request, None).await.unwrap();
    assert_eq!(answer.body.collect().await.unwrap().as_ref(), b"ok");
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_denied_address_is_refused_before_a_dial_however_it_is_written() {
    let private = AddressFilter::new(|address| match address {
        IpAddr::V4(v4) => !v4.is_private() && !v4.is_loopback(),
        IpAddr::V6(v6) => !v6.is_loopback() && v6.segments()[0] & 0xfe00 != 0xfc00,
    });
    let client = OriginClient::within(ClientSettings::default(), private).unwrap();
    for host in [
        "https://10.0.0.5",
        "https://[::ffff:10.0.0.5]",
        "https://[fd00::1]",
        "https://localhost",
        // Another way to write 127.0.0.1, which a system's resolver reads.
        "http://0x7f.1",
    ] {
        let uri = format!("{host}:1/kit.tar").parse().unwrap();
        let request = OriginRequest::new(http::Method::GET, uri, Duration::from_secs(5), "a kit");
        let refused = client.send(request, None).await.unwrap_err();
        assert!(
            matches!(refused, OriginError::AddressDenied { .. }),
            "{host}: {refused:?}"
        );
        assert_eq!(refused.fault(), Fault::Permanent);
    }
}
