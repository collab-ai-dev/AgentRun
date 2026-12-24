use clap::Parser;

use super::*;

fn tokens() -> Tokens {
    Tokens {
        store: "s".to_owned(),
        node_control: crate::keyring::NodeTokens::parse("node-a=node-a-control-token").unwrap(),
        warm_controller: None,
        migrator: None,
        toolkit_seal: agentrun_internal_api::seal::SealKeys::default(),
    }
}

#[test]
fn an_https_store_needs_an_identity() {
    let flags = Flags::parse_from([
        "agentrun-admin",
        "--worker-id",
        "w",
        "--store-url",
        "https://store:2671",
    ]);
    assert!(check(&flags, &tokens()).is_err());
    let flags = Flags::parse_from(["agentrun-admin", "--worker-id", "w"]);
    assert!(check(&flags, &tokens()).is_ok());
}

#[test]
fn a_token_leaves_the_host_in_cleartext_only_by_name() {
    let checked = |flags: &[&str]| {
        let base = ["agentrun-admin", "--worker-id", "w"];
        let flags = Flags::parse_from(base.iter().chain(flags));
        check(&flags, &tokens())
    };
    let store = ["--store-url", "http://store:2671"];
    let api = ["--api-server-url", "http://api:8443"];
    for url in [store, api] {
        let error = checked(&url).unwrap_err();
        assert!(error.to_string().contains("cleartext"), "{error}");
    }
    let named = ["--store-transport", "trusted-proxy"];
    assert!(checked(&[store, named].concat()).is_ok());
    let named = ["--api-server-transport", "trusted-proxy"];
    assert!(checked(&[api, named].concat()).is_ok());
}

#[test]
fn a_bad_redis_prefix_is_refused() {
    let flags = Flags::parse_from([
        "agentrun-admin",
        "--worker-id",
        "w",
        "--redis-key-prefix",
        "a b",
    ]);
    assert!(check(&flags, &tokens()).is_err());
}

#[test]
fn the_consumer_id_is_safe() {
    assert_eq!(consumer_id("Admin/Worker 1"), "admin-worker-1");
    assert_eq!(consumer_id(""), "admin");
    assert_eq!(consumer_id(&"x".repeat(80)).len(), 64);
}

#[test]
fn exports_follow_the_flags() {
    let flags = Flags::parse_from(["agentrun-admin", "--worker-id", "w"]);
    assert!(export_settings(&flags).is_none());
    let flags = Flags::parse_from([
        "agentrun-admin",
        "--worker-id",
        "w",
        "--metrics-file",
        "/tmp/m.prom",
    ]);
    let s = export_settings(&flags).unwrap();
    assert!(!s.exit_snapshot);
    assert!(s.periodic.is_some());
}
