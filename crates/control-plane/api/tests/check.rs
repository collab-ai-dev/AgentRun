//! `agentrun-api-server --check`: the file alone, and with `=full` every file that a start reads.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::Permissions;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::process::{Command, Output};

use rcgen::{CertificateParams, KeyPair, date_time_ymd};

const TOKENS: [&str; 5] = ["store", "acme", "globex", "identity", "control"];

fn config(dir: &Path) -> String {
    let dir = dir.display();
    format!(
        r#"
[api]
listen = "127.0.0.1:8443"
transport = "tls"
[tls]
certificate_file = "{dir}/crt"
key_file = "{dir}/key"
ca_file = "{dir}/crt"
[api_server]
replica_id = "api-0"
public_endpoint = "https://api.example.test"
ingress_endpoint = "https://ingress.example.test"
boot_snapshot_file = "{dir}/boot.json"
[placement]
domain = "cell-a"
[store]
url = "https://store.example.test"
token_file = "{dir}/store"
[ticket]
signing_key_id = "k1"
signing_seed_file = "{dir}/seed"
[[tenants]]
name = "acme"
token_file = "{dir}/acme"
auth_epoch = 1
[[tenants]]
name = "globex"
token_file = "{dir}/globex"
auth_epoch = 1
[[nodes]]
node_id = "nodea"
instance_uid = "0190f0e87c1a70008000000000000001"
identity_token_file = "{dir}/identity"
control_token_file = "{dir}/control"
"#
    )
}

fn secret(path: &Path, text: &str) {
    use std::io::Write;
    let _ = std::fs::remove_file(path);
    let mut options = std::fs::OpenOptions::new();
    let mut file = options
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    file.write_all(text.as_bytes()).unwrap();
}

/// A certificate that signs itself, good until `year`, and its key.
fn certificate(year: i32) -> (String, String) {
    let mut params = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
    params.not_before = date_time_ymd(1975, 1, 1);
    params.not_after = date_time_ymd(year, 1, 1);
    let key = KeyPair::generate().unwrap();
    (params.self_signed(&key).unwrap().pem(), key.serialize_pem())
}

fn files() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    secret(&at("config"), &config(dir.path()));
    for name in TOKENS {
        secret(&at(name), &format!("{name}-token-0123456789"));
    }
    secret(&at("seed"), "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8");
    let (crt, key) = certificate(4096);
    secret(&at("crt"), &crt);
    secret(&at("key"), &key);
    dir
}

fn check(dir: &Path, flag: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agentrun-api-server"))
        .arg("--config")
        .arg(dir.join("config"))
        .arg(flag)
        .output()
        .unwrap()
}

/// The words of a full check that refuses, where the check of the file alone finds nothing.
fn refused(dir: &Path) -> String {
    assert!(check(dir, "--check").status.success());
    let full = check(dir, "--check=full");
    assert!(!full.status.success());
    String::from_utf8(full.stderr).unwrap()
}

#[test]
fn a_full_check_reads_what_a_start_reads() {
    let dir = files();
    for flag in ["--check", "--check=full"] {
        let checked = check(dir.path(), flag);
        let said = String::from_utf8_lossy(&checked.stderr).into_owned();
        assert!(checked.status.success(), "{flag}: {said}");
    }
    assert!(!dir.path().join("boot.json").exists());
}

#[test]
fn a_full_check_finds_what_would_fail_the_start() {
    let dir = files();
    let at = |name: &str| dir.path().join(name);
    std::fs::remove_file(at("globex")).unwrap();
    assert!(refused(dir.path()).contains("globex"));

    secret(&at("globex"), "acme-token-0123456789");
    let two = refused(dir.path());
    assert!(!two.contains("0123456789"), "{two}");

    secret(&at("globex"), "globex-token-0123456789");
    std::fs::set_permissions(at("globex"), Permissions::from_mode(0o644)).unwrap();
    assert!(refused(dir.path()).contains("globex"));
    std::fs::set_permissions(at("globex"), Permissions::from_mode(0o600)).unwrap();

    let (crt, _) = certificate(4096);
    secret(&at("crt"), &crt);
    assert!(refused(dir.path()).contains("identity"));

    let (crt, key) = certificate(1999);
    secret(&at("crt"), &crt);
    secret(&at("key"), &key);
    assert!(refused(dir.path()).contains("valid"));
}
