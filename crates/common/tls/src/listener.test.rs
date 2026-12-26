use super::*;
use crate::support::Pki;

#[test]
fn modes_have_their_configuration_spellings() {
    for mode in [
        ListenerMode::LoopbackCleartext,
        ListenerMode::TrustedProxy,
        ListenerMode::Permissive,
        ListenerMode::Tls,
    ] {
        assert_eq!(mode.as_str().parse::<ListenerMode>().unwrap(), mode);
        assert_eq!(mode.to_string(), mode.as_str());
    }
    assert_eq!(ListenerMode::default(), ListenerMode::LoopbackCleartext);
    assert!(matches!(
        "mtls".parse::<ListenerMode>(),
        Err(Error::InvalidMode { .. })
    ));
    assert!(ListenerMode::Tls.serves_tls() && ListenerMode::Permissive.serves_tls());
    assert!(!ListenerMode::TrustedProxy.serves_tls());
}

#[test]
fn each_mode_is_refused_at_start_where_it_cannot_serve() {
    let loopback: SocketAddr = "127.0.0.1:8443".parse().unwrap();
    let loopback6: SocketAddr = "[::1]:8443".parse().unwrap();
    let public: SocketAddr = "0.0.0.0:8443".parse().unwrap();
    let identity = Pki::new("test ca").identity("node");

    assert!(
        ListenerMode::LoopbackCleartext
            .check(loopback, None)
            .is_ok()
    );
    assert!(
        ListenerMode::LoopbackCleartext
            .check(loopback6, None)
            .is_ok()
    );
    assert!(matches!(
        ListenerMode::LoopbackCleartext.check(public, Some(&identity)),
        Err(Error::NotLoopback { .. })
    ));
    assert!(ListenerMode::TrustedProxy.check(public, None).is_ok());
    for mode in [ListenerMode::Permissive, ListenerMode::Tls] {
        assert!(matches!(
            mode.check(public, None),
            Err(Error::NoIdentity { .. })
        ));
        assert!(mode.check(public, Some(&identity)).is_ok());
    }
}

#[test]
fn the_standard_bounds_hold() {
    let settings = ListenerSettings::new(ListenerMode::Tls, PeerCertificates::WherePresented);
    assert_eq!(settings.handshakes, 256);
    assert_eq!(settings.waiting, 4_096);
    assert_eq!(settings.waiting_per_address, 64);
    assert_eq!(settings.hello_timeout, Duration::from_secs(5));
    assert_eq!(settings.handshake_timeout, Duration::from_secs(3));
    assert_eq!(settings.queue, 1_024);
    assert_eq!(settings.accept_backoff, Duration::from_millis(50));
    assert_eq!(
        ListenerSettings::default().mode,
        ListenerMode::LoopbackCleartext
    );
}

#[tokio::test]
async fn a_refused_listener_binds_nothing() {
    let refused = HopListener::bind(
        "0.0.0.0:0".parse().unwrap(),
        ListenerSettings::default(),
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(refused, Error::NotLoopback { .. }));
    let tls = HopListener::bind(
        "127.0.0.1:0".parse().unwrap(),
        ListenerSettings::new(ListenerMode::Tls, PeerCertificates::Required),
        None,
    )
    .await
    .unwrap_err();
    assert!(matches!(tls, Error::NoIdentity { .. }));
}

#[tokio::test]
async fn a_cleartext_listener_hands_over_connections_with_nodelay() {
    let mut listener = HopListener::bind(
        "127.0.0.1:0".parse().unwrap(),
        ListenerSettings::default(),
        None,
    )
    .await
    .unwrap();
    let address = listener.local_addr();
    assert_eq!(listener.mode(), ListenerMode::LoopbackCleartext);
    let _client = TcpStream::connect(address).await.unwrap();
    let connection = listener.accept().await.unwrap();
    assert_eq!(connection.peer.transport, Transport::Cleartext);
    let HopStream::Cleartext(stream) = &connection.stream else {
        panic!("a cleartext listener hands over cleartext streams");
    };
    assert!(stream.nodelay().unwrap());
    assert!(format!("{connection:?}").contains("Cleartext"));
    assert!(format!("{listener:?}").contains("LoopbackCleartext"));
}

#[tokio::test]
async fn an_inherited_listener_serves_the_dials_waiting_in_its_backlog() {
    let kept = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = kept.local_addr().unwrap();
    // A dial made before the listener is taken waits in the backlog.
    let _early = TcpStream::connect(address).await.unwrap();
    let mut listener = HopListener::from_std(kept, ListenerSettings::default(), None).unwrap();
    assert_eq!(listener.local_addr(), address);
    let connection = listener.accept().await.unwrap();
    assert_eq!(connection.peer.transport, Transport::Cleartext);
    let _late = TcpStream::connect(address).await.unwrap();
    assert!(listener.accept().await.is_some());
}

#[tokio::test]
async fn an_inherited_listener_is_checked_as_a_bound_one() {
    let public = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let refused = HopListener::from_std(public, ListenerSettings::default(), None).unwrap_err();
    assert!(matches!(refused, Error::NotLoopback { .. }));
    let loopback = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let refused = HopListener::from_std(
        loopback,
        ListenerSettings::new(ListenerMode::Tls, PeerCertificates::Required),
        None,
    )
    .unwrap_err();
    assert!(matches!(refused, Error::NoIdentity { .. }));
}
