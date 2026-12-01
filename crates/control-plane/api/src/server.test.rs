use std::collections::BTreeMap;

use agentrun_internal_api::models as internal;

use super::*;
use crate::testkit::{node_record, snapshot};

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
    assert_eq!(tables.e2b.len(), 1);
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
    for (path, token) in [
        ("/s/globex", "acme-token-0123456789"),
        ("/s/nodea-control", "acme-token-0123456789"),
        ("/s/store", "data-plane-token-0123456789"),
        ("/s/nodea-id", "nodea-control-0123456789"),
    ] {
        let s = secrets();
        s.put(path, token);
        let read = read_secrets(&config, &s).unwrap();
        assert!(
            tables(&config, &read, &ids()).is_err(),
            "{path} shares a secret"
        );
    }
    let s = secrets();
    s.put("/s/acme", format!("e2b_{}", "a".repeat(64)));
    let read = read_secrets(&config, &s).unwrap();
    assert!(
        tables(&config, &read, &ids()).is_err(),
        "an E2B key that is also a bearer"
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
    assert!(read_secrets(&config, &MapSecrets::new()).is_err());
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
fn the_boot_snapshot_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("boot.json");
    assert!(BootSnapshot::read(&path).unwrap().is_none());
    let boot = BootSnapshot {
        tenants: vec![internal::TenantRecord {
            tenant_id: "tenant01".into(),
            name: "acme".into(),
            created_at: 1,
        }],
        policies: snapshot(3, vec![crate::testkit::policy("tenant01", 2, false)]),
        nodes: internal::NodeRegistrySnapshot {
            revision: 2,
            nodes: vec![node_record(
                "nodea",
                agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
                "node0001",
                "http://nodea",
            )],
        },
    };
    boot.write(&path).unwrap();
    assert_eq!(BootSnapshot::read(&path).unwrap().unwrap(), boot);
    std::fs::write(&path, b"{\"tenants\": 1}").unwrap();
    assert!(BootSnapshot::read(&path).is_err());
}

#[test]
fn the_host_of_an_origin() {
    assert_eq!(
        host_of("https://ingress.example.test:8443/x"),
        "ingress.example.test"
    );
    assert_eq!(host_of("http://a"), "a");
}
