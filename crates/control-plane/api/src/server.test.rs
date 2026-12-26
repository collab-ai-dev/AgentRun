use std::collections::BTreeMap;

use super::*;

const CONFIG: &str = r#"
[api]
listen = "127.0.0.1:8443"
transport = "loopback-cleartext"

[api_server]
replica_id = "api-0"
public_endpoint = "https://api.example.test"
ingress_endpoint = "https://ingress.example.test:8443/x"
boot_snapshot_file = "/tmp/boot.json"

[placement]
domain = "cell-a"

[store]
url = "http://store"
transport = "trusted-proxy"
token_file = "/s/store"

[ticket]
signing_key_id = "k1"
signing_seed_file = "/s/seed"

[e2b]
path_prefix = "/e2b"

[data_plane]
token_file = "/s/dp"

[[tenants]]
name = "acme"
token_file = "/s/acme"
auth_epoch = 2
e2b_key_file = "/s/acme-e2b"

[[tenants]]
name = "globex"
token_file = "/s/globex"
auth_epoch = 1
revoked = true

[[nodes]]
node_id = "nodea"
instance_uid = "0190f0e87c1a70008000000000000001"
identity_token_file = "/s/nodea-id"
control_token_file = "/s/nodea-control"
"#;

fn secrets() -> MapSecrets {
    let s = MapSecrets::new();
    s.put("/s/store", "store-token-0123456789");
    s.put("/s/seed", "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8");
    s.put("/s/dp", "data-plane-token-0123456789\n");
    s.put(
        "/s/acme",
        "acme-token-0123456789\nacme-token-2-0123456789\n",
    );
    s.put("/s/acme-e2b", format!("e2b_{}", "a".repeat(64)));
    s.put("/s/globex", "globex-token-0123456789");
    s.put("/s/nodea-id", "nodea-identity-0123456789");
    s.put("/s/nodea-control", "nodea-control-0123456789");
    s
}

fn ids() -> BTreeMap<String, TenantId> {
    [("acme".to_owned(), TenantId::parse("tenant01").unwrap())]
        .into_iter()
        .collect()
}

#[test]
fn tables_hold_every_credential_and_a_pending_tenant() {
    let config = ServerConfig::parse(CONFIG).unwrap();
    let read = read_secrets(&config, &secrets()).unwrap();
    let (tables, admissions) = tables(&config, &read, &ids()).unwrap();
    let ring = &tables.keyring;
    assert_eq!(
        ring.authenticate(b"acme-token-2-0123456789"),
        Some(Credential::Tenant {
            tenant: TenantId::parse("tenant01").unwrap(),
            epoch: 2
        })
    );
    assert_eq!(
        ring.authenticate(b"globex-token-0123456789"),
        Some(Credential::PendingTenant {
            name: "globex".into()
        })
    );
    assert_eq!(
        ring.authenticate(b"data-plane-token-0123456789"),
        Some(Credential::Role(Role::DataPlane))
    );
    assert!(matches!(
        ring.authenticate(b"nodea-identity-0123456789"),
        Some(Credential::Node(_))
    ));
    assert_eq!(ring.authenticate(b"nodea-control-0123456789"), None);
    assert_eq!(ring.authenticate(b"store-token-0123456789"), None);
    let key = format!("e2b_{}", "a".repeat(64));
    assert_eq!(
        ring.authenticate(key.as_bytes()),
        Some(Credential::E2bKey {
            tenant: TenantId::parse("tenant01").unwrap(),
            epoch: 2
        })
    );
    assert!(tables.revoked.is_empty(), "globex has no ID yet");
    assert!(
        admissions
            .instance(&NodeId::parse("nodea").unwrap())
            .is_some()
    );
}

#[test]
fn one_secret_held_by_two_identities_refuses_the_tables() {
    let config = ServerConfig::parse(CONFIG).unwrap();
    for (path, token, holders) in [
        ("/s/globex", "acme-token-0123456789", ["tenant01", "globex"]),
        (
            "/s/nodea-control",
            "acme-token-0123456789",
            ["tenant01", "nodea"],
        ),
        ("/s/store", "data-plane-token-0123456789", ["store", "data"]),
        (
            "/s/nodea-id",
            "nodea-control-0123456789",
            ["nodea", "nodea"],
        ),
    ] {
        let s = secrets();
        s.put(path, token);
        let read = read_secrets(&config, &s).unwrap();
        let refused = tables(&config, &read, &ids()).unwrap_err().to_string();
        for holder in holders {
            assert!(refused.contains(holder), "{path}: {refused}");
        }
        assert!(!refused.contains(token), "{path}: {refused}");
    }
    let s = secrets();
    s.put("/s/acme", format!("e2b_{}", "a".repeat(64)));
    let read = read_secrets(&config, &s).unwrap();
    assert!(
        tables(&config, &read, &ids()).is_err(),
        "an E2B key that is also a bearer"
    );
}

/// Every service and a second node, each with a file of its own.
const EVERY_IDENTITY: &str = r#"
[operator]
token_file = "/s/operator"

[metrics_scraper]
token_file = "/s/scraper"

[migration]
token_file = "/s/migrator"

[warm_controller]
token_file = "/s/warm"

[[nodes]]
node_id = "nodeb"
instance_uid = "0190f0e87c1a70008000000000000002"
identity_token_file = "/s/nodeb-id"
control_token_file = "/s/nodeb-control"
"#;

/// The file of each identity of [`EVERY_IDENTITY`] beside those of the configuration, its token,
/// and the words that name its holder.
const HOLDERS: [(&str, &str, &str); 12] = [
    ("/s/acme", "acme-token-0123456789", "tenant tenant01"),
    ("/s/globex", "globex-token-0123456789", "tenant globex"),
    (
        "/s/dp",
        "data-plane-token-0123456789",
        "the data_plane role",
    ),
    (
        "/s/operator",
        "operator-token-0123456789",
        "the operator role",
    ),
    (
        "/s/scraper",
        "scraper-token-0123456789",
        "the metrics_scraper role",
    ),
    (
        "/s/migrator",
        "migrator-token-0123456789",
        "the migrator role",
    ),
    (
        "/s/warm",
        "warm-token-0123456789",
        "the warm_controller role",
    ),
    ("/s/nodea-id", "nodea-identity-0123456789", "node nodea"),
    ("/s/nodeb-id", "nodeb-identity-0123456789", "node nodeb"),
    (
        "/s/nodea-control",
        "nodea-control-0123456789",
        "the control token of node nodea",
    ),
    (
        "/s/nodeb-control",
        "nodeb-control-0123456789",
        "the control token of node nodeb",
    ),
    ("/s/store", "store-token-0123456789", "the store token"),
];

/// The configuration with every identity, and its files.
fn full() -> (ServerConfig, MapSecrets) {
    let config = ServerConfig::parse(&format!("{CONFIG}{EVERY_IDENTITY}")).unwrap();
    let files = secrets();
    for (file, token, _) in HOLDERS {
        files.put(file, token);
    }
    (config, files)
}

#[test]
fn each_file_s_tokens_name_their_own_identity() {
    let (config, files) = full();
    // A token that a file lists twice is one identity, and a second one is of the same.
    files.put(
        "/s/warm",
        "warm-token-0123456789\nwarm-token-0123456789\nwarm-token-2-0123456789\n",
    );
    let read = read_secrets(&config, &files).unwrap();
    let (tables, _) = tables(&config, &read, &ids()).unwrap();
    let names = |token: &str| tables.keyring.authenticate(token.as_bytes());
    for (file, token, holder) in HOLDERS {
        let named = names(token).map(|credential| credential.to_string());
        // A node's control token and the store's are the server's own to show: they let nobody in.
        if file.ends_with("-control") || file == "/s/store" {
            assert_eq!(named, None, "{file}");
        } else {
            assert!(named.is_some_and(|name| name.starts_with(holder)), "{file}");
        }
    }
    assert_eq!(
        names("warm-token-2-0123456789"),
        Some(Credential::Role(Role::WarmController))
    );
}

#[test]
fn no_two_identities_share_a_secret_and_the_refusal_names_both() {
    for (n, (first, token, holder)) in HOLDERS.iter().enumerate() {
        for (second, _, other) in &HOLDERS[n + 1..] {
            let (config, files) = full();
            files.put(second, *token);
            let read = read_secrets(&config, &files).unwrap();
            let refused = tables(&config, &read, &ids());
            let refused = refused.err().map(|error| error.to_string());
            let refused = refused.unwrap_or_else(|| panic!("{first} and {second}"));
            for name in [holder, other] {
                assert!(refused.contains(name), "{first} and {second}: {refused}");
            }
            assert!(!refused.contains(token), "{refused}");
        }
    }
}

/// A tenant's file of E2B keys holds the key its clients leave and the one they move to.
#[test]
fn a_tenant_has_one_to_four_e2b_keys_each_its_own() {
    let config = ServerConfig::parse(CONFIG).unwrap();
    let key = |digit: char| format!("e2b_{}", digit.to_string().repeat(64));
    let of = |lines: &[String]| {
        let s = secrets();
        s.put("/s/acme-e2b", lines.join("\n"));
        let read = read_secrets(&config, &s)?;
        tables(&config, &read, &ids()).map(|(tables, _)| tables.keyring)
    };
    let four = ['a', 'b', 'c', 'd'].map(key);
    let ring = of(&four).unwrap();
    for key in &four {
        assert!(matches!(
            ring.authenticate(key.as_bytes()),
            Some(Credential::E2bKey { epoch: 2, .. })
        ));
    }
    let five = ['a', 'b', 'c', 'd', 'e'].map(key);
    let error = of(&five).unwrap_err().to_string();
    assert!(error.contains("holds 5 keys, and at most 4"), "{error}");
    // One that is no key names its tenant and not its text.
    let error = of(&[key('a'), "e2b_nothexadecimal".to_owned()])
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("tenant acme") && !error.contains("nothex"),
        "{error}"
    );
}

#[test]
fn a_missing_or_malformed_secret_refuses_the_read() {
    let config = ServerConfig::parse(CONFIG).unwrap();
    let s = secrets();
    s.put("/s/acme-e2b", "not-a-key");
    assert!(read_secrets(&config, &s).is_err());
    let s = secrets();
    s.put(
        "/s/store",
        "store-token-0123456789\nstore-token-2-0123456789",
    );
    assert!(
        read_secrets(&config, &s).is_err(),
        "the store token is one token"
    );
    let gone = CONFIG.replace("\"/s/store\"", "\"/s/nowhere\"");
    let gone = read_secrets(&ServerConfig::parse(&gone).unwrap(), &secrets());
    let refused = gone.err().map(|error| error.to_string());
    let refused = refused.unwrap_or_else(|| panic!("a file that is not there"));
    assert!(refused.contains("/s/nowhere"), "{refused}");
}

const SEAL_KEY: &str = "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8";

#[test]
fn a_full_check_reads_every_secret_and_asks_nobody() {
    let config = ServerConfig::parse(CONFIG).unwrap();
    check_secrets(&config, &secrets()).unwrap();
    for (file, text) in [
        ("/s/globex", "acme-token-0123456789"),
        ("/s/nodea-control", "data-plane-token-0123456789"),
        ("/s/seed", "no seed"),
        ("/s/dp", ""),
    ] {
        let wrong = secrets();
        wrong.put(file, text);
        assert!(check_secrets(&config, &wrong).is_err(), "{file}");
    }
    let listed = CONFIG.replace(
        "signing_seed_file = \"/s/seed\"\n",
        "signing_seed_file = \"/s/seed\"\nverifier_keys = [{ kid = \"k1\", public_key = \"11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo\" }]\n",
    );
    let error = check_secrets(&ServerConfig::parse(&listed).unwrap(), &secrets()).unwrap_err();
    assert!(error.to_string().contains("verifier_keys"), "{error}");
}

fn sealing() -> ServerConfig {
    ServerConfig::parse(&format!(
        "{CONFIG}\n[toolkits]\nseal_key_file = \"/s/seal\"\n"
    ))
    .unwrap()
}

#[test]
fn the_toolkit_seal_keys_are_read_with_the_secrets() {
    let config = ServerConfig::parse(CONFIG).unwrap();
    let read = read_secrets(&config, &secrets()).unwrap();
    assert!(read.toolkit_seal.is_empty(), "no [toolkits], no key");
    let s = secrets();
    s.put("/s/seal", format!("{SEAL_KEY}\n"));
    let read = read_secrets(&sealing(), &s).unwrap();
    assert_eq!(read.toolkit_seal.len(), 1);
    tables(&sealing(), &read, &ids()).unwrap();
    // A seal key is one identity: no bearer, token or other secret may hold it.
    for path in ["/s/acme", "/s/store", "/s/nodea-control", "/s/dp"] {
        let s = secrets();
        s.put("/s/seal", SEAL_KEY);
        s.put(path, SEAL_KEY);
        let read = read_secrets(&sealing(), &s).unwrap();
        assert!(
            tables(&sealing(), &read, &ids()).is_err(),
            "{path} holds the seal key"
        );
    }
    // A key file that is not keys is refused without quoting it.
    let s = secrets();
    s.put("/s/seal", "not-a-seal-key-0123456789");
    let error = match read_secrets(&sealing(), &s) {
        Err(error) => error,
        Ok(_) => panic!("a malformed seal key is read"),
    };
    assert!(!error.to_string().contains("not-a-seal-key"), "{error}");
    assert!(read_secrets(&sealing(), &secrets()).is_err(), "no key file");
}

#[test]
fn a_tenant_s_policy_and_terms_come_from_its_section() {
    let config = ServerConfig::parse(CONFIG).unwrap();
    let section = &config.tenants[1];
    let policy = policy_of(section, TenantId::parse("tenant02").unwrap(), 9);
    assert!(policy.revoked);
    assert_eq!(policy.auth_epoch, 1);
    assert_eq!(policy.updated_at, 9);
    let terms = terms_of(section).unwrap();
    assert_eq!(terms.max_queued_operations, 1_000);
    assert_eq!(terms.max_running_sandboxes, 10_000);
}

#[test]
fn the_host_of_an_origin() {
    assert_eq!(
        host_of("https://ingress.example.test:8443/x"),
        "ingress.example.test"
    );
    assert_eq!(host_of("http://a"), "a");
}
