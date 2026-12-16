//! The API server's deploy example, which every managed-cell drill builds its file from, parses
//! and checks as it stands.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_cp_api::config::ServerConfig;

const EXAMPLE: &str = include_str!("../../../../deploy/api-server.example.toml");

#[test]
fn the_api_server_s_deploy_example_parses_and_checks() {
    let config = ServerConfig::parse(EXAMPLE).unwrap();
    config.check().unwrap();
    assert_eq!(config.api_server.replica_id, "api-0");
    assert_eq!(config.tenants.len(), 1);
    assert_eq!(config.tenants[0].name, "accept01");
    assert_eq!(config.nodes.len(), 1);
    assert!(config.redis.is_some());
    assert!(config.transport().is_ok());
}
