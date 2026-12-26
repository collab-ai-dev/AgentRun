use bytes::Bytes;
use http_body_util::Full;

use super::*;
use crate::support::Pki;

#[test]
fn the_standard_bounds_hold() {
    let settings = ConnectorSettings::default();
    assert_eq!(settings.connect_timeout, Duration::from_secs(1));
    assert_eq!(settings.idle_per_peer, 32);
    assert_eq!(settings.idle_timeout, Duration::from_secs(600));
    assert_eq!(settings.max_age, Duration::from_secs(3_600));
    assert_eq!(settings.ping_interval, Duration::from_secs(20));
    assert_eq!(settings.ping_timeout, Duration::from_secs(10));
}

#[tokio::test]
async fn an_internal_hop_dials_https_only() {
    let connector = HopConnector::new(
        Pki::new("test ca").identity("api"),
        ConnectorSettings::default(),
    );
    let refused = connector
        .dial(&"http://127.0.0.1:1/".parse().unwrap())
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::NotHttps { .. }));
    assert!(format!("{connector:?}").contains("HopConnector"));
}

#[tokio::test]
async fn a_closed_port_answers_a_connect_error() {
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let connector = HopConnector::new(
        Pki::new("test ca").identity("api"),
        ConnectorSettings::default(),
    );
    let refused = connector
        .dial(&format!("https://127.0.0.1:{port}/").parse().unwrap())
        .await
        .unwrap_err();
    assert!(
        matches!(refused, Error::Connect { .. } | Error::TimedOut { .. }),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_grpc_channel_takes_an_https_origin_only() {
    let pool: PooledConnector<Full<Bytes>> = PooledConnector::new(
        Pki::new("test ca").identity("api"),
        ConnectorSettings::default(),
    );
    let channel = pool
        .grpc(&"https://node-7.cell:2672".parse().unwrap())
        .unwrap();
    assert_eq!(channel.origin(), "https://node-7.cell:2672");
    assert!(
        pool.grpc(&"https://node-7.cell:2672/".parse().unwrap())
            .is_ok()
    );
    for origin in [
        "http://node-7.cell:2672",
        "https://node-7.cell:2672/agentrun.Facts",
    ] {
        assert!(
            matches!(
                pool.grpc(&origin.parse().unwrap()),
                Err(Error::InvalidOrigin { .. })
            ),
            "{origin}"
        );
    }
    assert_eq!(pool.settings(), ConnectorSettings::default());
    assert!(format!("{channel:?}").contains("node-7.cell"));
}

#[tokio::test]
async fn one_bound_covers_the_connect_and_the_handshake() {
    // A process that hangs: the kernel completes its connections, nobody answers a handshake.
    let hung = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = hung.local_addr().unwrap().port();
    let connector = HopConnector::new(
        Pki::new("test ca").identity("api"),
        ConnectorSettings {
            dial_timeout: Duration::from_millis(200),
            ..ConnectorSettings::default()
        },
    );
    let started = std::time::Instant::now();
    let refused = connector
        .dial(&format!("https://127.0.0.1:{port}/").parse().unwrap())
        .await
        .unwrap_err();
    assert!(
        matches!(
            refused,
            Error::TimedOut {
                step: "TLS handshake",
                ..
            }
        ),
        "{refused:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(1));
}
