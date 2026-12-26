use std::sync::Arc;

use agentrun_node_channel::net::v1 as wire;
use http::{HeaderMap, HeaderValue, Method};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::route::SdkRoute;
use crate::support::{run, running, sandbox};

#[test]
fn the_allow_list_is_exact() {
    assert!(admits(&Method::POST, "/process.Process/Start"));
    assert!(admits(&Method::POST, "/filesystem.Filesystem/ListDir"));
    assert!(admits(&Method::GET, "/files"));
    assert!(admits(&Method::POST, "/files"));
    assert!(admits(&Method::GET, "/health"));
    for (method, path) in [
        (Method::GET, "/process.Process/Start"),
        (Method::POST, "/process.Process/Kill"),
        (Method::POST, "/process.Process/Start/"),
        (Method::POST, "/process.Process/St%61rt"),
        (Method::POST, "/init"),
        (Method::GET, "/envs"),
        (Method::GET, "/metrics"),
        (Method::PUT, "/files"),
        (Method::DELETE, "/files"),
        (Method::POST, "/files/compose"),
        (Method::GET, "/files/"),
        (Method::POST, "/health"),
    ] {
        assert!(!admits(&method, path), "{method} {path}");
    }
}

#[test]
fn the_route_takes_no_upgrade_and_one_basic_authorization_at_most() {
    let empty = HeaderMap::new();
    assert!(check(&Method::GET, "/health", &empty, false).is_ok());
    let upgrade = check(&Method::GET, "/health", &empty, true).unwrap_err();
    assert_eq!(
        upgrade.data_plane_code(),
        Some(DataPlaneCode::InvalidIngressRequest)
    );

    let mut basic = HeaderMap::new();
    basic.insert(AUTHORIZATION, HeaderValue::from_static("Basic dXNlcjo="));
    assert!(check(&Method::GET, "/health", &basic, false).is_ok());
    let mut bearer = HeaderMap::new();
    bearer.insert(AUTHORIZATION, HeaderValue::from_static("Bearer x"));
    assert_eq!(
        check(&Method::GET, "/health", &bearer, false)
            .unwrap_err()
            .data_plane_code(),
        Some(DataPlaneCode::InvalidIngressRequest)
    );
    let mut two = basic.clone();
    two.append(AUTHORIZATION, HeaderValue::from_static("Basic eA=="));
    assert!(check(&Method::GET, "/health", &two, false).is_err());

    let denied = check(&Method::POST, "/init", &empty, false).unwrap_err();
    assert_eq!(
        denied.data_plane_code(),
        Some(DataPlaneCode::CapabilityScopeDenied)
    );
}

fn closed_route(epoch: u64) -> Route {
    let mut route = running(sandbox(1), run(1, 1));
    route.sdk = Some(SdkRoute {
        port: 49_983,
        epoch,
        credential: None,
    });
    route
}

fn closes(receiver: &mut mpsc::Receiver<wire::FromNet>) -> Vec<u64> {
    let mut epochs = Vec::new();
    while let Ok(message) = receiver.try_recv() {
        if let Some(wire::from_net::Message::SdkClosed(closed)) = message.message {
            assert_eq!(closed.sandbox_id, sandbox(1).to_string());
            epochs.push(closed.epoch);
        }
    }
    epochs
}

#[test]
fn a_closed_route_is_acknowledged_once_drained() {
    let link = Arc::new(ControlLink::new());
    let (sender, mut receiver) = mpsc::channel(16);
    link.attach(1, sender);
    let sessions = Arc::new(SandboxSessions::new(None, &CancellationToken::new()));
    let route = Arc::new(closed_route(3));

    let flight = SdkFlight::start(Arc::clone(&sessions), Arc::clone(&route), Arc::clone(&link));
    follow(&route, &sessions, &link);
    assert!(
        closes(&mut receiver).is_empty(),
        "a request is still in flight"
    );
    drop(flight);
    assert_eq!(closes(&mut receiver), vec![3]);

    // A close with nothing in flight is acknowledged at once.
    follow(&closed_route(4), &sessions, &link);
    assert_eq!(closes(&mut receiver), vec![4]);

    // An open route forgets a pending close.
    let flight = SdkFlight::start(Arc::clone(&sessions), Arc::clone(&route), Arc::clone(&link));
    follow(&closed_route(5), &sessions, &link);
    follow(&running(sandbox(1), run(1, 1)), &sessions, &link);
    drop(flight);
    assert!(closes(&mut receiver).is_empty());
}
