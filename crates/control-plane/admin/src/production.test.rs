use clap::Parser;

use super::*;

#[test]
fn an_https_store_needs_an_identity() {
    let flags = Flags::parse_from([
        "agentrun-admin",
        "--worker-id",
        "w",
        "--store-url",
        "https://store:2671",
    ]);
    assert!(check(&flags).is_err());
    let flags = Flags::parse_from(["agentrun-admin", "--worker-id", "w"]);
    assert!(check(&flags).is_ok());
}

#[test]
fn a_token_leaves_the_host_in_cleartext_only_by_name() {
    let checked = |flags: &[&str]| {
        let base = ["agentrun-admin", "--worker-id", "w"];
        let flags = Flags::parse_from(base.iter().chain(flags));
        check(&flags)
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
    assert!(checked(&[&api[..], &named, &TOKENS].concat()).is_ok());
}

/// The files of the two roles by which a worker calls an API server.
const TOKENS: [&str; 4] = [
    "--warm-controller-token-file",
    "/warm",
    "--migrator-token-file",
    "/migrator",
];

/// Each would start, and then do nothing for some part of the cell.
#[test]
fn a_worker_that_cannot_call_its_api_servers_does_not_start() {
    let checked = |flags: &[&str]| {
        let base = ["agentrun-admin", "--worker-id", "w"];
        let flags = Flags::parse_from(base.iter().chain(flags));
        check(&flags).map(drop).map_err(|e| e.to_string())
    };
    let api = |url| ["--api-server-url", url];
    let one = api("http://127.0.0.1:1");
    let (warm, migrator) = TOKENS.split_at(2);
    assert_eq!(checked(&[&one, &TOKENS[..]].concat()), Ok(()));
    assert_eq!(
        checked(&[&one, migrator, &["--no-warm-controller"]].concat()),
        Ok(())
    );
    for (flags, named) in [
        ([&one, migrator].concat(), "--warm-controller-token-file"),
        ([&one, warm].concat(), "--migrator-token-file"),
        (
            [&one[..], &["--no-warm-controller"]].concat(),
            "--migrator-token-file",
        ),
        (
            [&api("ftp://127.0.0.1"), &TOKENS[..]].concat(),
            "ftp://127.0.0.1",
        ),
        ([&api("127.0.0.1:1"), &TOKENS[..]].concat(), "127.0.0.1:1"),
        ([&api("https://api"), &TOKENS[..]].concat(), "certificate"),
        ([&one.repeat(17), &TOKENS[..]].concat(), "--api-server-url"),
        (vec!["--start-timeout-secs", "9"], "start_timeout_secs"),
    ] {
        let refused = checked(&flags).unwrap_err();
        assert!(refused.contains(named), "{named}: {refused}");
    }
    assert_eq!(checked(&[&one.repeat(16), &TOKENS[..]].concat()), Ok(()));
    assert_eq!(checked(&TOKENS), Ok(()), "no server to call, and no stock");
    let both = ["agentrun-admin", "--no-warm-controller"];
    assert!(Flags::try_parse_from(both.iter().chain(warm)).is_err());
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
    assert!(check(&flags).is_err());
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
