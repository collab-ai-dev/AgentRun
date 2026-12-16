//! The ingress's deploy example parses as it stands, and its keys and scheme read.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use agentrun_dp_ingress::IngressConfig;

const EXAMPLE: &str = include_str!("../../../../deploy/ingress.example.toml");

#[test]
fn the_ingress_s_deploy_example_parses_and_its_keys_read() {
    let config = IngressConfig::parse(EXAMPLE, Path::new("ingress.example.toml")).unwrap();
    assert_eq!(config.key_set().unwrap().len(), 1);
    assert!(config.scheme().is_ok());
    assert_eq!(config.control_plane.endpoints.len(), 2);
    assert!(config.tls.is_some());
}
