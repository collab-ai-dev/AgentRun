use super::*;

fn file(text: &str) -> Result<Settings> {
    FileSettings::parse(text)?.settle()
}

const MINIMAL: &str = r#"
browser_origin = "https://desktop.example.com"
owner_endpoints = ["https://node-1.example:8443"]
assets_dir = "/usr/share/agentrun/desktop-web"
"#;

#[test]
fn a_minimal_file_takes_the_defaults() {
    let settings = file(MINIMAL).unwrap();
    assert_eq!(settings.listen.to_string(), DEFAULT_LISTEN);
    assert_eq!(settings.metrics_listen.to_string(), DEFAULT_METRICS_LISTEN);
    assert_eq!(settings.limits, Limits::default());
    assert_eq!(settings.limits.max_connections, 128);
    assert_eq!(settings.limits.message_bytes, 1 << 20);
    assert_eq!(settings.limits.write_buffer_bytes, 2 << 20);
    assert_eq!(settings.limits.handshake_bytes, 16 << 10);
    assert_eq!(settings.limits.io_timeout, Duration::from_secs(20));
    assert_eq!(settings.limits.heartbeat, Duration::from_secs(20));
    assert_eq!(
        settings.browser_origin.as_str(),
        "https://desktop.example.com"
    );
    assert_eq!(
        settings.browser_origin.socket_origin(),
        "wss://desktop.example.com"
    );
    assert_eq!(settings.limits.silence, Duration::from_secs(90));
    assert_eq!(settings.limits.owner, Duration::from_secs(60));
    assert_eq!(settings.stop, StopPhases::default());
    assert_eq!(settings.owners.read().unwrap().unwrap().len(), 1);
    assert!(settings.owner_ca_file.is_none());
}

#[test]
fn every_key_is_read_and_flags_override_the_file() {
    let text = r#"
listen = "127.0.0.1:9000"
browser_origin = "https://desktop.example.com:8443"
owner_endpoints = ["https://node-1.example:8443", "https://node-2.example:8443"]
assets_dir = "/srv/assets"
owner_ca_file = "/etc/agentrun-desktop-gateway/owner-ca.pem"
metrics_listen = "127.0.0.1:9001"
trusted_proxy_cidrs = ["127.0.0.0/8"]
max_connections = 4096
max_negotiating = 32
max_sessions_per_sandbox = 2
negotiation_timeout_secs = 30
owner_timeout_secs = 90
io_timeout_secs = 10
heartbeat_secs = 15
silence_secs = 60
lame_duck_secs = 10
session_drain_secs = 600
"#;
    let settings = file(text).unwrap();
    assert!(
        settings
            .trusted_proxies
            .trusts("127.0.0.1".parse().unwrap())
    );
    assert_eq!(settings.limits.max_negotiating, 32);
    assert_eq!(settings.limits.max_sessions_per_sandbox, 2);
    assert_eq!(settings.limits.negotiation, Duration::from_secs(30));
    assert_eq!(settings.limits.owner, Duration::from_secs(90));
    assert_eq!(settings.limits.io_timeout, Duration::from_secs(10));
    assert_eq!(settings.limits.heartbeat, Duration::from_secs(15));
    assert_eq!(settings.limits.silence, Duration::from_secs(60));
    assert_eq!(settings.stop.lame_duck, Duration::from_secs(10));
    assert_eq!(settings.stop.drain, Duration::from_secs(600));
    assert_eq!(settings.listen.port(), 9000);
    assert_eq!(settings.metrics_listen.port(), 9001);
    assert_eq!(settings.limits.max_connections, 4096);
    assert_eq!(settings.owners.read().unwrap().unwrap().len(), 2);
    let over = FileSettings {
        max_connections: Some(1),
        listen: Some("127.0.0.1:9100".parse().unwrap()),
        ..FileSettings::default()
    };
    let settings = FileSettings::parse(text)
        .unwrap()
        .overlay(over)
        .settle()
        .unwrap();
    assert_eq!(settings.limits.max_connections, 1);
    assert_eq!(settings.listen.port(), 9100);
    assert_eq!(settings.metrics_listen.port(), 9001);
}

#[test]
fn unknown_keys_values_out_of_range_and_bad_combinations_fail() {
    let cases = [
        format!("{MINIMAL}\nunknown = 1"),
        format!("{MINIMAL}\nmax_connections = 0"),
        format!("{MINIMAL}\nmax_connections = 4097"),
        format!("{MINIMAL}\nlisten = \"0.0.0.0:2683\""),
        format!("{MINIMAL}\nlisten = \"127.0.0.1:2684\""),
        format!("{MINIMAL}\nmetrics_listen = \"0.0.0.0:2684\""),
        format!("{MINIMAL}\nmetrics_token_file = \"/etc/scraper.token\"\nmetrics_open = true"),
        format!("{MINIMAL}\nowner_ca_file = \"relative.pem\""),
        format!("{MINIMAL}\nowner_table_file = \"/run/nodes.json\""),
        format!("{MINIMAL}\ntrusted_proxy_cidrs = [\"localhost\"]"),
        format!("{MINIMAL}\nmax_negotiating = 0"),
        format!("{MINIMAL}\nmax_sessions_per_sandbox = 65"),
        format!("{MINIMAL}\nowner_timeout_secs = 121"),
        format!("{MINIMAL}\nsilence_secs = 29"),
        format!("{MINIMAL}\nsession_drain_secs = 3601"),
        MINIMAL.replace("/usr/share", "usr/share"),
        MINIMAL.replace("[\"https://node-1.example:8443\"]", "[]"),
        MINIMAL.replace("https://node-1.example:8443", "ftp://node"),
        MINIMAL.replace("assets_dir", "# assets_dir"),
        MINIMAL.replace("browser_origin", "# browser_origin"),
        MINIMAL.replace("owner_endpoints", "# owner_endpoints"),
        "not toml at all [".to_string(),
    ];
    for text in cases {
        assert!(file(&text).is_err(), "{text}");
    }
}

#[test]
fn an_origin_that_is_not_one_is_refused_by_its_key() {
    let text = MINIMAL.replace("https://desktop.example.com", "http://desktop.example.com/");
    let error = file(&text).unwrap_err().to_string();
    assert!(error.contains("browser_origin"), "{error}");
}

#[test]
fn the_silence_is_at_least_two_heartbeats_and_the_refusal_names_both() {
    let error = file(&format!("{MINIMAL}\nheartbeat_secs = 60")).unwrap_err();
    let text = error.to_string();
    assert!(
        text.contains("silence_secs") && text.contains("heartbeat_secs"),
        "{text}"
    );
    file(&format!(
        "{MINIMAL}\nheartbeat_secs = 60\nsilence_secs = 120"
    ))
    .unwrap();
}
