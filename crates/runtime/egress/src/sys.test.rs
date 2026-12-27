use super::*;

/// The kernel side is refused, typed, where there is no Linux.
#[cfg(not(target_os = "linux"))]
#[tokio::test]
async fn interception_is_refused_as_unsupported_off_linux() {
    let file: OwnedFd = tempfile::tempfile().unwrap().into();
    let entered = enter(&file).unwrap_err();
    let bound = listeners(&["127.0.0.1:0".parse().unwrap()], "tap0", 1, false).unwrap_err();
    for refused in [entered, bound] {
        assert_eq!(refused.kind(), io::ErrorKind::Unsupported);
    }
    let refused = MarkedUpstream
        .connect("127.0.0.1:9".parse().unwrap(), Dial::alone(1))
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
    match MarkedUpstream.connect(address, Dial::alone(1)).await {
        Ok(_) => {}
        Err(error) => assert_ne!(error.kind(), io::ErrorKind::Unsupported),
    }
}

/// Linux: every address of 127.0.0.0/8 is the host's there. The mark needs CAP_NET_ADMIN, so it
/// says nothing where the runner has none.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_server_of_the_node_s_own_is_dialed_from_the_source_kept_for_it() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let dial = Dial::alone(1).to_own_server();
    match MarkedUpstream.connect(address, dial).await {
        Ok(stream) => {
            let source = agentrun_network_policy::FORWARD_SOURCE;
            assert_eq!(stream.local_addr().unwrap().ip(), source);
        }
        Err(error) => assert_eq!(error.kind(), io::ErrorKind::PermissionDenied),
    }
}

// Linux only: the bind probe answers there; elsewhere every address counts as held.
#[cfg(target_os = "linux")]
#[test]
fn the_kernel_answers_whether_the_node_holds_an_address() {
    for held in ["127.0.0.1", "0.0.0.0", "127.0.0.2"] {
        assert!(node_holds(held.parse().unwrap()), "{held}");
    }
    assert!(!node_holds("203.0.113.254".parse().unwrap()));
}

#[cfg(not(target_os = "linux"))]
#[test]
fn every_address_is_held_off_linux() {
    assert!(node_holds("203.0.113.254".parse().unwrap()));
    assert!(node_holds("127.0.0.1".parse().unwrap()));
}

// Linux only: the original destination comes as a control message of Linux's.
#[cfg(target_os = "linux")]
#[test]
fn a_datagram_comes_with_its_sender_and_its_destination() {
    use std::os::fd::AsFd;
    let listener = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    nix::sys::socket::setsockopt(&listener, nix::sys::socket::sockopt::Ipv4OrigDstAddr, &true)
        .unwrap();
    listener.set_nonblocking(true).unwrap();
    let to = listener.local_addr().unwrap();
    let sender = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    sender.send_to(b"ping", to).unwrap();
    let mut buffer = [0u8; 64];
    let mut control = datagram_control();
    let mut datagram = None;
    for _ in 0..100 {
        match receive_datagram(listener.as_fd(), &mut buffer, &mut control) {
            Ok(received) => {
                datagram = Some(received);
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(error) => panic!("{error}"),
        }
    }
    let datagram = datagram.unwrap();
    assert_eq!(datagram.length, 4);
    assert_eq!(&buffer[..4], b"ping");
    assert_eq!(datagram.peer, sender.local_addr().unwrap());
    assert_eq!(datagram.destination, to);
}
