//! The files an operator starts the store from: the manifest, and the unit with its file of flags.
//! The binary takes the flags of each, and reads every file that they name once a pod's first
//! container, or an operator, has put it there.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use agentrun_secret_file::test_support::refuses_each_spoiled_secret;
use rcgen::{CertificateParams, KeyPair, date_time_ymd};
use serde_json::Value;

const MANIFEST: &str = include_str!("../../../../deploy/kubernetes/control-plane/store.yaml");
const UNIT: &str = include_str!("../../../../deploy/systemd/agentrun-store.service");
const FLAGS: &str = include_str!("../../../../deploy/store.example.env");
const POD_SECRETS: &str = "/run/agentrun-store/secrets";
const HOST_SECRETS: &str = "/etc/agentrun-store";

fn store(args: &[String]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agentrun-store"))
        .args(args)
        .output()
        .unwrap()
}

/// The pod of the manifest, and the arguments of one of its containers.
fn pod() -> Value {
    let objects = serde_saphyr::from_multiple::<Value>(MANIFEST).unwrap();
    let deployment = objects.iter().find(|o| o["kind"] == "Deployment").unwrap();
    deployment["spec"]["template"]["spec"].clone()
}

fn args(container: &Value) -> Vec<String> {
    let args = container["args"].as_array().unwrap();
    args.iter()
        .map(|a| a.as_str().unwrap().to_owned())
        .collect()
}

/// The arguments of the unit's command of `key`, with the flags of its environment file.
fn unit_args(key: &str) -> Vec<String> {
    let of = |text: &str, key: &str| {
        let text = text.replace("\\\n", " ");
        let of_key = |l: &str| l.strip_prefix(key)?.strip_prefix('=').map(str::to_owned);
        let mut lines = text.lines().filter_map(of_key);
        let value = lines.next().unwrap();
        assert!(lines.next().is_none(), "{key} is there twice");
        value
    };
    let flags = of(FLAGS, "AGENTRUN_STORE_FLAGS");
    let command = of(UNIT, key).replace("$AGENTRUN_STORE_FLAGS", &flags);
    let mut words = command.split_whitespace().map(str::to_owned);
    assert_eq!(words.next().as_deref(), Some("/usr/bin/agentrun-store"));
    words.collect()
}

/// Every secret that the files ask for.
fn put_secrets(dir: &Path, mode: u32) {
    let mut params = CertificateParams::new(vec!["agentrun-store".to_owned()]).unwrap();
    params.not_before = date_time_ymd(1975, 1, 1);
    params.not_after = date_time_ymd(4096, 1, 1);
    let key = KeyPair::generate().unwrap();
    let certificate = params.self_signed(&key).unwrap().pem();
    for (name, text) in [
        ("postgres-url", "host=db user=agentrun password=0123456789"),
        ("postgres-ca.crt", &certificate),
        ("api-server.token", "api-server-token-0123456789"),
        ("admin-worker.token", "admin-worker-token-0123456789"),
        ("collector.token", "collector-token-0123456789"),
        ("scraper.token", "scraper-token-0123456789"),
        ("tls.crt", &certificate),
        ("tls.key", &key.serialize_pem()),
        ("ca.crt", &certificate),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    }
}

fn check(args: Vec<String>, from: &str, to: &Path) -> Output {
    let moved = args
        .into_iter()
        .map(|a| a.replace(from, to.to_str().unwrap()));
    let mut args: Vec<String> = moved.collect();
    if !args.contains(&"--check".to_owned()) {
        args.push("--check".to_owned());
    }
    store(&args)
}

#[test]
fn a_pod_of_the_manifest_starts_with_the_secret_that_it_asks_for() {
    let pod = pod();
    let mounted = tempfile::tempdir().unwrap();
    put_secrets(mounted.path(), 0o440);
    let copied = tempfile::tempdir().unwrap();
    let copy: Vec<String> = args(&pod["initContainers"][0])
        .into_iter()
        .map(|a| a.replace("/run/secrets-in", mounted.path().to_str().unwrap()))
        .map(|a| a.replace(POD_SECRETS, copied.path().to_str().unwrap()))
        .collect();
    let output = store(&copy);
    assert!(output.status.success(), "{output:?}");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("0123456789"));

    let run = || args(&pod["containers"][0]);
    let output = check(run(), POD_SECRETS, copied.path());
    assert!(output.status.success(), "{output:?}");
    let public = ["postgres-ca.crt", "tls.crt", "ca.crt"];
    let start = || check(run(), POD_SECRETS, copied.path());
    assert_eq!(
        refuses_each_spoiled_secret(copied.path(), &public, start),
        6
    );
    // The mounted Secret itself is no secret file, and one that is missing is named.
    assert!(!check(run(), POD_SECRETS, mounted.path()).status.success());
    std::fs::remove_file(copied.path().join("scraper.token")).unwrap();
    let output = check(run(), POD_SECRETS, copied.path());
    assert!(!output.status.success());
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(said.contains("scraper.token"), "{said}");
}

#[test]
fn the_unit_starts_with_the_flags_of_its_example() {
    let secrets = tempfile::tempdir().unwrap();
    put_secrets(secrets.path(), 0o400);
    assert!(unit_args("ExecStartPre").contains(&"--check".to_owned()));
    assert!(!unit_args("ExecStart").contains(&"--check".to_owned()));
    for key in ["ExecStartPre", "ExecStart"] {
        let output = check(unit_args(key), HOST_SECRETS, secrets.path());
        assert!(output.status.success(), "{key}: {output:?}");
    }
}
