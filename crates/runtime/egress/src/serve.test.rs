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
    let answers = async {
        let mut query = [0; 16];
        let (length, from) = server.recv_from(&mut query).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        server.send_to(&query[..length], from).await.unwrap();
    };
    let (answer, ()) = tokio::join!(
        tokio::time::timeout(limit, exchange(&socket, b"asked")),
        answers
    );
    assert_eq!(answer.unwrap().unwrap(), b"asked");
    drop(server);
    let socket = connected(address).await;
    let refused = tokio::time::timeout(limit, exchange(&socket, b"asked")).await;
    let error = refused.unwrap().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ConnectionRefused);
}
