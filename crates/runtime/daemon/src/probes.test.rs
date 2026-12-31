#![allow(clippy::unwrap_used, clippy::expect_used)]

use NodeNetworkRequirement::{EgressConnectV4, EgressConnectV6};

use super::*;

#[tokio::test]
async fn a_family_is_reached_while_its_endpoint_answers() {
    let endpoint = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut endpoints = ProbeSettings {
        ipv4_endpoint: Some(endpoint.local_addr().unwrap()),
        // Nothing listens there: port 1 of the loopback refuses.
        ipv6_endpoint: Some("[::1]:1".parse().unwrap()),
    };
    let probe = NetworkProbe::default();
    assert!(probe.reached().is_empty(), "nothing is known before a look");
    probe.look(&endpoints).await;
    assert_eq!(probe.reached(), [EgressConnectV4]);
    // The port of an endpoint that is gone may be another's by now: one that nobody has.
    endpoints.ipv4_endpoint = Some("127.0.0.1:1".parse().unwrap());
    probe.look(&endpoints).await;
    assert!(probe.reached().is_empty(), "the next look says so");
}

#[test]
fn an_answer_lapses_where_no_look_ends_any_more() {
    let probe = NetworkProbe::default();
    let at = Instant::now();
    probe.found(vec![EgressConnectV4, EgressConnectV6], at);
    assert_eq!(probe.at(at + HOLDS), [EgressConnectV4, EgressConnectV6]);
    assert!(probe.at(at + HOLDS + Duration::from_secs(1)).is_empty());
}

#[test]
fn a_route_is_asked_for_and_nothing_is_sent() {
    assert!(has_route("127.0.0.1:9".parse().unwrap()));
}
