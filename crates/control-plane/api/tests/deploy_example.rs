//! The API server's deploy example, which every managed-cell drill builds its file from, parses
//! and checks as it stands, and so does a migration drill's edit of it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_cp_api::config::{RateMode, ServerConfig};
use toml::Value;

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

/// The shipped Deployment runs as many replicas as the example says there are.
#[test]
fn the_example_states_the_replicas_the_manifest_runs() {
    let manifest = include_str!("../../../../deploy/kubernetes/control-plane/api-server.yaml");
    let runs = manifest
        .lines()
        .find_map(|line| line.strip_prefix("  replicas: "))
        .unwrap();
    let config = ServerConfig::parse(EXAMPLE).unwrap();
    assert_eq!(config.placement.replicas.to_string(), runs);
}

/// Every setting under `value`, by its path. An element of a list goes by its place in it.
fn settings(value: &Value, at: &str, found: &mut Vec<String>) {
    let below = |key: &str| match at {
        "" => key.to_owned(),
        at => format!("{at}.{key}"),
    };
    match value {
        Value::Table(table) => {
            for (key, value) in table {
                settings(value, &below(key), found);
            }
        }
        Value::Array(items) if items.iter().all(Value::is_table) => {
            for (place, value) in items.iter().enumerate() {
                settings(value, &below(&place.to_string()), found);
            }
        }
        _ => found.push(at.to_owned()),
    }
}

/// Other values a setting may have: one of them parses.
fn others(value: &Value) -> Vec<Value> {
    match value {
        Value::Integer(n) => vec![Value::Integer(n + 1)],
        Value::Float(n) => vec![Value::Float(n + 1.0)],
        Value::Boolean(on) => vec![Value::Boolean(!on)],
        Value::String(text) => [
            "enforced",
            "local_rate_limit",
            "off",
            "hardware",
            "none",
            "0.0.0.0:9443",
            "optional",
        ]
        .into_iter()
        .map(str::to_owned)
        .chain([format!("{text}x")])
        .map(Value::String)
        .rev()
        .collect(),
        other => panic!("another kind of setting: {other}"),
    }
}

fn at<'a>(document: &'a mut Value, path: &str) -> &'a mut Value {
    path.split('.')
        .fold(document, |value, key| match key.parse::<usize>() {
            Ok(place) => &mut value[place],
            Err(_) => &mut value[key],
        })
}

/// Whether a reload applies the setting at `path`.
fn reloads(path: &str) -> bool {
    let secret = path.ends_with("_file")
        && !["tls.", "metrics.", "api_server."]
            .iter()
            .any(|section| path.starts_with(section));
    secret
        || path == "placement.replicas"
        || ["tenants.", "nodes.", "ticket."]
            .iter()
            .any(|section| path.starts_with(section))
}

/// A reload applies each setting or refuses to: none is taken and left without effect.
#[test]
fn a_reload_applies_or_names_every_setting_of_the_example() {
    let running = ServerConfig::parse(EXAMPLE).unwrap();
    let document: Value = toml::from_str(EXAMPLE).unwrap();
    let mut paths = Vec::new();
    settings(&document, "", &mut paths);
    assert!(paths.len() > 100, "{}", paths.len());
    for path in &paths {
        let mut document = document.clone();
        let held = at(&mut document, path).clone();
        let next: ServerConfig = others(&held)
            .into_iter()
            .find_map(|other| {
                *at(&mut document, path) = other;
                document.clone().try_into().ok()
            })
            .unwrap_or_else(|| panic!("{path} takes no other value"));
        match next.reloadable_from(&running) {
            Ok(()) => assert!(reloads(path), "{path} is taken and does nothing"),
            // A tenant under another name is one that is gone.
            Err(_) if path == "tenants.0.name" => {}
            Err(error) => {
                assert!(!reloads(path), "{path}: {error}");
                assert!(error.to_string().contains(path.as_str()), "{path}: {error}");
            }
        }
    }
}
