use super::*;

#[test]
#[allow(clippy::useless_conversion)]
fn a_hub_descriptor_must_be_the_named_namespace() {
    let file: OwnedFd = tempfile::tempfile().unwrap().into();
    let stat = rustix::fs::fstat(&file).unwrap();
    let named = wire::NamespaceIdentity {
        device: u64::try_from(stat.st_dev).unwrap(),
        inode: u64::try_from(stat.st_ino).unwrap(),
    };
    assert!(check_jail(&file, Some(&named)).is_ok());
    let other = wire::NamespaceIdentity {
        inode: named.inode + 1,
        ..named
    };
    assert!(check_jail(&file, Some(&other)).is_err());
    assert!(check_jail(&file, None).is_err());
}

/// A name server that is not there is known at once, by the error its host sends back, and a
/// server that answers late is waited for.
#[tokio::test]
async fn a_lookup_ends_with_its_answer_or_with_the_error_of_the_server_s_host() {
    let connected = async |server: SocketAddr| {
        let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        socket.connect(server).await.unwrap();
        socket
    };
    let server = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let address = server.local_addr().unwrap();
    let socket = connected(address).await;
    let limit = std::time::Duration::from_secs(10);
    let message = dns::build_query(7, "a.test", dns::rtype::A);
    let query = dns::parse_query(&message).unwrap();
    let good = crate::support::response(&message, 0, &[]);
    // One of the largest size that the query takes, and more.
    let mut large = good.clone();
    large.resize(dns::CLASSIC_UDP_BYTES + 100, 0);
    for (sent, taken) in [(&good, good.len()), (&large, dns::CLASSIC_UDP_BYTES + 1)] {
        let answers = async {
            let mut asked = [0; 64];
            let (length, from) = server.recv_from(&mut asked).await.unwrap();
            assert_eq!(asked[..length], message);
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            // A forged one with another ID ends no wait.
            let mut forged = good.clone();
            forged[0] ^= 1;
            server.send_to(&forged, from).await.unwrap();
            server.send_to(sent, from).await.unwrap();
        };
        let asking = tokio::time::timeout(limit, exchange(&socket, &query, &message));
        let (answer, ()) = tokio::join!(asking, answers);
        assert_eq!(answer.unwrap().unwrap(), sent[..taken]);
    }
    drop(server);
    let socket = connected(address).await;
    let refused = tokio::time::timeout(limit, exchange(&socket, &query, &message)).await;
    let error = refused.unwrap().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ConnectionRefused);
}
