//! The ingress's deploy example is refused for its placeholder key alone: with a real key in its
//! place it parses, and its keys and scheme read.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use agentrun_dp_ingress::IngressConfig;
use agentrun_ticket::{KeyId, TicketIssuer};

const EXAMPLE: &str = include_str!("../../../../deploy/ingress.example.toml");
/// The all-zero key the example ships: a point of small order, which the ingress refuses at start.
const PLACEHOLDER: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

#[test]
fn the_ingress_s_deploy_example_is_refused_for_its_placeholder_key_alone() {
    let path = Path::new("ingress.example.toml");
    assert_eq!(EXAMPLE.matches(PLACEHOLDER).count(), 1);
    assert!(IngressConfig::parse(EXAMPLE, path).is_err());
    let kid = KeyId::parse("cell-a-1").unwrap();
    let key = TicketIssuer::new(kid, &[7; 32])
        .issuer_key()
        .public_key_text();
    let config = IngressConfig::parse(&EXAMPLE.replace(PLACEHOLDER, &key), path).unwrap();
    assert_eq!(config.key_set().unwrap().len(), 1);
    assert!(config.scheme().is_ok());
    assert_eq!(config.control_plane.endpoints.len(), 2);
    assert!(config.tls.is_some());
    assert!(
        config
            .metrics
            .settings()
            .unwrap()
            .is_some_and(|export| export.exit_snapshot)
    );
}
