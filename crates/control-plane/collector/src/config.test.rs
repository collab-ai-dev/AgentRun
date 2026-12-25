use std::path::Path;

use agentrun_internal_api::models::CondemnationMode;
use agentrun_tls::PeerGuard as _;

use super::*;

const ORIGIN: &str = r#"
[origin]
kind = "filesystem"
id = "o1"
root = "/var/lib/agentrun/origin"
"#;

/// Every configuration names them, and no check reads them.
const TOKENS: &str = r#"
store_token_file = "/etc/agentrun-collector/store.token"
node_control_token_file = "/etc/agentrun-collector/nodes.tokens"
"#;

fn parse(text: &str) -> Result<CollectorConfig, CollectorError> {
    CollectorConfig::parse(&format!("{TOKENS}{text}"), Path::new("collector.toml"))
}

#[test]
fn the_token_files_are_required() {
    let error = CollectorConfig::parse(ORIGIN, Path::new("collector.toml")).unwrap_err();
    assert!(
        format!("{error:?}").contains("store_token_file"),
        "{error:?}"
    );
}

#[test]
fn the_defaults_are_the_documented_ones() {
    let config = parse(ORIGIN).unwrap();
    assert_eq!(config.store_url, DEFAULT_STORE_URL);
    let c = config.collector;
    assert_eq!(c.mode, CondemnationMode::DryRun, "every default runs dry");
    assert_eq!(c.interval_secs, 600);
    assert_eq!(c.lease_ttl_secs, 60);
    assert_eq!(c.min_object_age_secs, 86_400);
    assert_eq!(c.max_candidates, 10_000);
    assert_eq!(c.call_timeout_secs, 20);
    assert_eq!(c.delete_concurrency, 16);
    assert_eq!(c.node_concurrency, 16);
    assert_eq!(config.metrics.listen.to_string(), "127.0.0.1:2673");
    assert!(config.tls.is_none());
    assert_eq!(config.origin.id(), "o1");
}

#[test]
fn every_setting_is_read() {
    let text = format!(
        r#"
store_url = "https://store.cell:2671"
[collector]
mode = "observe"
interval_secs = 30
lease_ttl_secs = 90
min_object_age_secs = 3600
max_candidates = 50000
call_timeout_secs = 5
delete_concurrency = 4
node_concurrency = 8
[node_addresses]
require_tls = true
allowed_cidrs = ["10.0.0.0/8"]
require_name = true
[metrics]
listen = "0.0.0.0:9000"
token_file = "/etc/agentrun-collector/scraper.token"
[tls]
certificate = "/etc/agentrun-collector/cert.pem"
key = "/etc/agentrun-collector/key.pem"
ca = "/etc/agentrun-collector/ca.pem"
{ORIGIN}"#
    );
    let config = parse(&text).unwrap();
    assert_eq!(config.collector.mode, CondemnationMode::Observe);
    assert_eq!(config.collector.lease_ttl().as_secs(), 90);
    assert_eq!(config.collector.min_object_age().as_secs(), 3600);
    assert_eq!(config.collector.call_timeout().as_secs(), 5);
    assert_eq!(config.collector.interval().as_secs(), 30);
    let nodes = config.stated_nodes().unwrap();
    assert!(nodes.addresses().require_tls);
    assert_eq!(nodes.addresses().allowed.len(), 1);
    let demand = nodes
        .demand(&"https://10.0.0.1:1".parse().unwrap())
        .unwrap();
    assert!(demand.name.is_some(), "no node was told");
    assert_eq!(config.metrics.listen.port(), 9000);
    let access = config.metrics.access();
    access.check(config.metrics.listen).unwrap();
    assert!(access.token_file.unwrap().ends_with("scraper.token"));
    let files = config.tls.unwrap().files();
    assert!(files.key.ends_with("key.pem"));
}

#[test]
fn an_unknown_key_is_refused() {
    let text = format!("[collector]\nmodee = \"enforce\"\n{ORIGIN}");
    assert!(matches!(
        parse(&text),
        Err(CollectorError::ParseConfig { .. })
    ));
    let text = format!("colour = 1\n{ORIGIN}");
    assert!(parse(&text).is_err());
}

#[test]
fn a_collector_that_deletes_is_refused() {
    let text = format!("[collector]\nmode = \"enforce\"\n{ORIGIN}");
    let refused = parse(&text).unwrap_err();
    assert!(matches!(refused, CollectorError::InvalidConfig { .. }));
    assert!(refused.to_string().contains("enforce"), "{refused}");
}

#[test]
fn an_unknown_mode_is_refused() {
    let text = format!("[collector]\nmode = \"delete_everything\"\n{ORIGIN}");
    assert!(parse(&text).is_err());
}

#[test]
fn the_origin_is_required_and_checked() {
    assert!(parse("").is_err());
    let text = "[origin]\nkind = \"filesystem\"\nid = \"Not An Id\"\nroot = \"/x\"\n";
    assert!(matches!(parse(text), Err(CollectorError::Origin { .. })));
}

#[test]
fn bounds_are_refused_out_of_range() {
    for line in [
        "interval_secs = 0",
        "lease_ttl_secs = 2",
        "lease_ttl_secs = 301",
        "call_timeout_secs = 0",
        "call_timeout_secs = 60",
        "max_candidates = 0",
        "max_candidates = 50001",
        "delete_concurrency = 0",
        "node_concurrency = 0",
        "node_concurrency = 1025",
    ] {
        let text = format!("[collector]\n{line}\n{ORIGIN}");
        assert!(
            matches!(parse(&text), Err(CollectorError::InvalidConfig { .. })),
            "{line} is refused"
        );
    }
}

#[test]
fn the_call_timeout_stays_below_the_lease() {
    let text = format!("[collector]\nlease_ttl_secs = 3\ncall_timeout_secs = 2\n{ORIGIN}");
    assert!(parse(&text).is_ok());
    let text = format!("[collector]\nlease_ttl_secs = 3\ncall_timeout_secs = 3\n{ORIGIN}");
    assert!(parse(&text).is_err());
}

#[test]
fn an_https_store_needs_an_identity() {
    let text = format!("store_url = \"https://store:2671\"\n{ORIGIN}");
    assert!(matches!(
        parse(&text),
        Err(CollectorError::InvalidConfig { .. })
    ));
}

#[test]
fn a_token_leaves_the_host_in_cleartext_only_by_name() {
    let remote = "store_url = \"http://store:2671\"";
    let error = parse(&format!("{remote}\n{ORIGIN}")).unwrap_err();
    assert!(error.to_string().contains("cleartext"), "{error}");
    let named = format!("{remote}\nstore_transport = \"trusted-proxy\"\n{ORIGIN}");
    assert!(parse(&named).is_ok());
    let unknown = format!("{remote}\nstore_transport = \"cleartext\"\n{ORIGIN}");
    assert!(parse(&unknown).is_err());
}

#[test]
fn where_the_nodes_may_be_follows_the_way_to_the_store() {
    let rule = |text: &str| {
        let config = parse(&format!("{text}\n{ORIGIN}")).unwrap();
        config.stated_nodes().unwrap().addresses().as_ref().clone()
    };
    // A store on this host is the cell of a developer, with its nodes beside it.
    let beside = rule("");
    assert!(beside.own_host && !beside.require_tls);
    let tls = "store_url = \"https://store.cell:2671\"";
    let files = "[tls]\ncertificate = \"/c\"\nkey = \"/k\"\nca = \"/a\"";
    let far = rule(&format!("{tls}\n{files}"));
    assert!(!far.own_host && far.require_tls);
    let vouched = rule(&format!(
        "{tls}\n[node_addresses]\nrequire_tls = false\n{files}"
    ));
    assert!(!vouched.require_tls);

    let bad = format!("[node_addresses]\nallowed_cidrs = [\"10.0.0.0/33\"]\n{ORIGIN}");
    let refused = parse(&bad).unwrap_err().to_string();
    assert!(
        refused.contains("node_addresses.allowed_cidrs"),
        "{refused}"
    );
}

#[test]
fn a_store_url_is_http_or_https() {
    for url in ["store:2671", "ftp://store", "http://", "http://bad host"] {
        let text = format!("store_url = \"{url}\"\n{ORIGIN}");
        assert!(parse(&text).is_err(), "{url} is refused");
    }
}
