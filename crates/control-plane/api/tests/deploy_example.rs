//! The API server's deploy example, which every managed-cell drill builds its file from, parses
//! and checks as it stands, and so does a migration drill's edit of it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_cp_api::config::{RateMode, ServerConfig};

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
    // A copied cell serves the e2b facade, and its tenant's rate limits count in shadow.
    assert!(config.e2b.is_some());
    assert_eq!(
        config.tenants[0].rate_limits.as_ref().map(|r| r.mode),
        Some(RateMode::Shadow)
    );
    assert!(
        config
            .metrics
            .settings()
            .unwrap()
            .is_some_and(|export| export.exit_snapshot)
    );
    // A copied cell offers migration: the section states every setting.
    assert!(
        config
            .migration
            .as_ref()
            .unwrap()
            .settings()
            .unwrap()
            .is_some()
    );
}

/// The network the example offers in a comment is one a cell takes.
#[test]
fn the_example_s_default_network_checks() {
    let text = EXAMPLE.replace("\n# default_network = ", "\ndefault_network = ");
    assert_ne!(text, EXAMPLE);
    let config = ServerConfig::parse(&text).unwrap();
    config.check().unwrap();
    assert!(config.api_server.default_network.is_some());
}

/// The example with each `key = from` line of its own set to `key = to`.
fn edited(edits: &[(&str, &str, &str)]) -> String {
    let mut text = EXAMPLE.to_owned();
    for (key, from, to) in edits {
        let line = format!("\n{key} = {from}\n");
        assert_eq!(text.matches(&line).count(), 1, "{key}");
        text = text.replace(&line, &format!("\n{key} = {to}\n"));
    }
    text
}

#[test]
fn a_drill_s_migration_edit_of_the_example_checks() {
    // A stop that ends within a minute, with and without the memory rounds.
    for rounds in ["8", "0"] {
        let text = edited(&[("stop_timeout_secs", "120", "20"), ("rounds", "8", rounds)]);
        let config = ServerConfig::parse(&text).unwrap();
        config.check().unwrap();
        let settings = config
            .migration
            .as_ref()
            .unwrap()
            .settings()
            .unwrap()
            .unwrap();
        assert_eq!(settings.stop_timeout_secs, 20);
        assert_eq!(settings.rounds.to_string(), rounds);
    }
}
