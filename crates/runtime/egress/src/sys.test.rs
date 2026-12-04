use super::*;

/// The kernel side is refused, typed, where there is no Linux.
#[cfg(not(target_os = "linux"))]
#[tokio::test]
async fn interception_is_refused_as_unsupported_off_linux() {
    let file: OwnedFd = tempfile::tempfile().unwrap().into();
    let refused = bind_in_hub(file, &["127.0.0.1:0".parse().unwrap()], 1).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::Unsupported);
    let refused = MarkedUpstream
        .connect("127.0.0.1:9".parse().unwrap(), 1)
        .await
        .unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::Unsupported);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stream = TcpStream::connect(listener.local_addr().unwrap())
        .await
        .unwrap();
    assert_eq!(
        original_destination(&stream).unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
}

/// Linux: a marked connect needs CAP_NET_ADMIN, which a test runner rarely holds; it is
/// refused as permission, never as unsupported.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_marked_connect_is_a_kernel_call_on_linux() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    match MarkedUpstream.connect(address, 1).await {
        Ok(_) => {}
        Err(error) => assert_ne!(error.kind(), io::ErrorKind::Unsupported),
    }
}
