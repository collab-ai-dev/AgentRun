use std::path::Path;

use agentrun_ticket::{ForwardedScheme, KeyId, TicketIssuer};

use super::*;

fn public_key() -> String {
    TicketIssuer::new(KeyId::parse("k1").unwrap(), &[7u8; 32])
        .issuer_key()
        .public_key_text()
}

fn text(extra_top: &str, extra_cp: &str) -> String {
    format!(
        r#"
listen = "0.0.0.0:8080"
metadata_key_file = "/etc/agentrun-ingress/forwarding.key"
ticket_keys = [{{ kid = "k1", public_key = "{}" }}]
{extra_top}
[control_plane]
endpoints = ["http://api-1.cell:2700"]
service_token_file = "/etc/agentrun-ingress/service.token"
node_table_file = "/var/lib/agentrun-ingress/nodes.json"
{extra_cp}
"#,
        public_key()
    )
}

fn parse(text: &str) -> Result<IngressConfig, IngressError> {
    IngressConfig::parse(text, Path::new("ingress.toml"))
}

#[test]
fn the_defaults_hold() {
    let config = parse(&text("", "")).unwrap();
    assert_eq!(config.scheme().unwrap(), ForwardedScheme::Https);
    assert_eq!(config.max_connections, 16_384);
    assert_eq!(config.owner_connect_timeout().as_millis(), 300);
    assert_eq!(config.head_bounds().body_idle.as_secs(), 620);
    assert_eq!(config.head_bounds().head.as_secs(), 120);
    assert_eq!(config.stop_bounds().drain.as_secs(), 10);
    assert_eq!(config.stop_bounds().lame_duck.as_secs(), 5);
    assert_eq!(config.clock_skew_secs, 30);
    assert_eq!(config.sdk_domain, None);
    assert_eq!(config.control_plane.node_table_refresh_secs, 30);
    assert_eq!(config.control_plane.unknown_tag_refresh_ms, 1_000);
    assert_eq!(config.control_plane.route_cache_entries, 65_536);
    assert_eq!(config.control_plane.lookup_timeout_ms, 2_000);
    assert_eq!(config.key_set().unwrap().len(), 1);
    assert!(config.trusted_proxies().unwrap().is_empty());
}

#[test]
fn every_setting_is_read() {
    let config = parse(&text(
        r#"public_scheme = "http"
trusted_proxy_cidrs = ["10.0.0.0/8", "::1/128"]
max_connections = 4
owner_connect_timeout_ms = 500
request_idle_timeout_ms = 3000
response_header_timeout_ms = 2000
drain_secs = 3
clock_skew_secs = 5
metrics = { exit_file = "/run/agentrun-ingress/exit.prom" }
sdk_domain = "sdk.example.com""#,
        r#"node_table_refresh_secs = 20
unknown_tag_refresh_ms = 250
route_cache_entries = 128
lookup_timeout_ms = 700"#,
    ))
    .unwrap();
    assert_eq!(config.scheme().unwrap(), ForwardedScheme::Http);
    assert_eq!(config.trusted_proxies().unwrap().len(), 2);
    assert_eq!(config.sdk_domain.as_deref(), Some("sdk.example.com"));
    assert_eq!(config.control_plane.route_cache_entries, 128);
    assert_eq!(config.control_plane.node_table_refresh_secs, 20);
    let export = config.metrics.settings().unwrap().unwrap();
    assert!(export.exit_snapshot && export.periodic.is_none());
}

#[test]
fn where_the_owners_may_be_follows_the_way_to_the_api_servers() {
    let rule = |servers: &str, more: &str| {
        let text = text("", more).replace("http://api-1.cell:2700", servers);
        let files = "[tls]\ncertificate = \"/c\"\nkey = \"/k\"\nca = \"/a\"";
        parse(&format!("{text}\n{files}"))?.owner_addresses()
    };
    let far = rule("https://api-1.cell:2700", "").unwrap();
    assert!(far.require_tls && !far.own_host && far.allowed.is_empty());
    let beside = rule("http://127.0.0.1:2700", "").unwrap();
    assert!(!beside.require_tls && beside.own_host);
    let stated = "[node_addresses]\nrequire_tls = false\nallowed_cidrs = [\"10.0.0.0/8\"]";
    let stated = rule("https://api-1.cell:2700", stated).unwrap();
    assert!(!stated.require_tls && stated.allowed.len() == 1);
    let bad = "[node_addresses]\nallowed_cidrs = [\"10.0.0.0\"]";
    let refused = rule("https://api-1.cell:2700", bad).unwrap_err();
    let refused = refused.to_string();
    assert!(
        refused.contains("node_addresses.allowed_cidrs"),
        "{refused}"
    );
}

#[test]
fn unknown_keys_and_bad_values_are_refused() {
    let bad_top = [
        "colour = 1",
        "public_scheme = \"ftp\"",
        "trusted_proxy_cidrs = [\"10.0.0.0/33\"]",
        "max_connections = 0",
        "max_client_connections = 16383",
        "tenant_share_percent = 0",
        "tenant_share_from_percent = 101",
        "max_connections_per_sandbox = 0",
        "handshake_timeout_ms = 5000",
        "owner_connect_timeout_ms = 0",
        "owner_connect_timeout_ms = 5001",
        "request_idle_timeout_ms = 99",
        "request_idle_timeout_ms = 3600001",
        "response_header_timeout_ms = 99",
        "response_header_timeout_ms = 3600001",
        "owner_connect_timeout_ms = 400\nresponse_header_timeout_ms = 400",
        "clock_skew_secs = 301",
        "drain_secs = 0",
        "drain_secs = 301",
        "max_connections = 1000001",
        "tenant_share_percent = 101",
        "sdk_domain = \"SDK.Example.com\"",
        "sdk_domain = \"bad..domain\"",
        "sdk_domain = \"\"",
        "lame_duck_secs = 61",
        "client_idle_timeout_secs = 0",
        "relay_idle_timeout_secs = 59",
        "sdk_domain = \"localhost\"",
        "browser_domain = \"apps\"",
        "sdk_domain = \"a.example\"\nbrowser_domain = \"a.example\"",
        "metrics = { exit_file = \"exit.prom\" }",
        "metrics = { periodic = { file = \"/run/now.prom\", interval_secs = 9 } }",
    ];
    for line in bad_top {
        assert!(parse(&text(line, "")).is_err(), "{line} is refused");
    }
    let bad_cp = [
        "node_table_refresh_secs = 0",
        "node_table_refresh_secs = 3601",
        "unknown_tag_refresh_ms = 99",
        "unknown_tag_refresh_ms = 60001",
        "route_cache_entries = 63",
        "route_cache_entries = 10000001",
        "lookup_timeout_ms = 99",
        "lookup_timeout_ms = 30001",
        "surprise = true",
    ];
    for line in bad_cp {
        assert!(parse(&text("", line)).is_err(), "{line} is refused");
    }
}

#[test]
fn a_replica_needs_a_place_for_its_node_table() {
    let without = text("", "").replace("node_table_file", "# node_table_file");
    let refused = format!("{:?}", parse(&without).unwrap_err());
    assert!(refused.contains("node_table_file"), "{refused}");
}

#[test]
fn the_ticket_keys_are_checked() {
    let config = text("", "").replace(&public_key(), "not-a-key");
    assert!(matches!(parse(&config), Err(IngressError::Key { .. })));
    let none = text("", "").replace(
        &format!(
            "ticket_keys = [{{ kid = \"k1\", public_key = \"{}\" }}]",
            public_key()
        ),
        "ticket_keys = []",
    );
    assert!(matches!(
        parse(&none),
        Err(IngressError::InvalidConfig { .. })
    ));
}

#[test]
fn endpoints_are_origins_and_https_needs_an_identity() {
    for endpoint in [
        "api.cell:2700",
        "ftp://api",
        "http://api/path",
        "http://api/?q=1",
    ] {
        let config = text("", "").replace("http://api-1.cell:2700", endpoint);
        assert!(parse(&config).is_err(), "{endpoint} is refused");
    }
    let https = text("", "").replace("http://api-1.cell:2700", "https://api-1.cell:2700");
    assert!(parse(&https).is_err());
    let with_tls =
        format!("{https}\n[tls]\ncertificate = \"/c.pem\"\nkey = \"/k.pem\"\nca = \"/ca.pem\"\n");
    let config = parse(&with_tls).unwrap();
    assert!(config.tls.unwrap().files().key.ends_with("k.pem"));
    let none = text("", "").replace("[\"http://api-1.cell:2700\"]", "[]");
    assert!(parse(&none).is_err());
}

#[test]
fn origin_urls_are_checked() {
    assert!(check_origin_url("x", "http://node-a.cell:8443").is_ok());
    assert!(check_origin_url("x", "https://node-a.cell:8443/").is_ok());
    assert!(check_origin_url("x", "node-a.cell:8443").is_err());
    assert!(check_origin_url("x", "http://node-a.cell:8443/x").is_err());
}

#[test]
fn the_shares_follow_the_replica_s_bound() {
    let bounds = |extra: &str| parse(&text(extra, "")).unwrap().admission_bounds();
    let shipped = bounds("");
    assert_eq!(
        (
            shipped.relays,
            shipped.share_from,
            shipped.tenant_share,
            shipped.sandbox
        ),
        (16_384, 8_192, 4_096, 1_024)
    );
    assert_eq!(bounds("max_connections = 1000").sandbox, 250);
    assert_eq!(bounds("max_connections = 100").sandbox, 64);
    let single = bounds("max_connections = 3\ntenant_share_percent = 100");
    assert_eq!(single.tenant_share, 3);
    assert_eq!(bounds("max_connections = 3").tenant_share, 1);
}

#[test]
fn an_api_server_is_named_once() {
    let listed = |endpoints: &str| {
        let text = text("", "");
        let line = text.lines().find(|l| l.starts_with("endpoints")).unwrap();
        parse(&text.replace(line, &format!("endpoints = [{endpoints}]")))
    };
    assert!(listed("\"http://a.example\", \"http://b.example\"").is_ok());
    assert!(listed("\"http://a.example\", \"http://a.example/\"").is_err());
    let many: Vec<String> = (0..17)
        .map(|n| format!("\"http://a{n}.example\""))
        .collect();
    assert!(listed(&many[..16].join(",")).is_ok());
    assert!(listed(&many.join(",")).is_err());
}

#[test]
fn a_service_token_is_one_line_of_visible_characters() {
    let config = parse(&text("", "")).unwrap();
    assert!(config.check_service_token(&"t".repeat(16)).is_ok());
    assert!(config.check_service_token(&"t".repeat(4_096)).is_ok());
    let long = "t".repeat(4_097);
    for bad in [
        "short",
        "one-whole-token\nanother-whole-token",
        "a token with spaces",
        &long,
    ] {
        let refused = config.check_service_token(bad).unwrap_err().to_string();
        assert!(refused.contains("token"), "{refused}");
        assert!(!refused.contains(bad), "a secret in an error");
    }
}
