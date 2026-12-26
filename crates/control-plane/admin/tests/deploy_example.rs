//! The files an operator starts the admin worker from: the manifest, and the unit with its file of
//! flags. The binary takes the flags of each, and reads every file that they name once a pod's
//! first container, or an operator, has put it there.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use agentrun_secret_file::test_support::refuses_each_spoiled_secret;
use rcgen::{CertificateParams, KeyPair, date_time_ymd};
use serde_json::Value;

const MANIFEST: &str = include_str!("../../../../deploy/kubernetes/control-plane/admin.yaml");
const UNIT: &str = include_str!("../../../../deploy/systemd/agentrun-admin.service");
const FLAGS: &str = include_str!("../../../../deploy/admin.example.env");
const POD_SECRETS: &str = "/run/agentrun-admin/secrets";
const HOST_SECRETS: &str = "/etc/agentrun-admin";

fn admin(args: &[String]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agentrun-admin"))
        .args(args)
        .output()
        .unwrap()
}

/// The arguments of the manifest's containers: the one that copies the secrets, and the worker.
fn pod_args() -> (Vec<String>, Vec<String>) {
    let objects = serde_saphyr::from_multiple::<Value>(MANIFEST).unwrap();
    let deployment = objects.iter().find(|o| o["kind"] == "Deployment").unwrap();
    let pod = &deployment["spec"]["template"]["spec"];
    let args = |container: &Value| {
        let args = container["args"].as_array().unwrap();
        let args = args.iter().map(|a| a.as_str().unwrap());
        args.map(|a| a.replace("$(POD_NAME)", "pod-0")).collect()
    };
    (args(&pod["initContainers"][0]), args(&pod["containers"][0]))
}

/// The arguments of the unit's command of `key`, with the flags of its environment file.
fn unit_args(key: &str) -> Vec<String> {
    let of = |text: &str, key: &str| {
        let text = text.replace("\\\n", " ");
        let of_key = |l: &'_ str| l.strip_prefix(key)?.strip_prefix('=').map(str::to_owned);
        let mut lines = text.lines().filter_map(of_key);
        let value = lines.next().unwrap();
        assert!(lines.next().is_none(), "{key} is there twice");
        value
    };
    let command = of(UNIT, key)
        .replace("%H", "host-0")
        .replace("$AGENTRUN_ADMIN_FLAGS", &of(FLAGS, "AGENTRUN_ADMIN_FLAGS"));
    let mut words = command.split_whitespace().map(str::to_owned);
    assert_eq!(words.next().as_deref(), Some("/usr/bin/agentrun-admin"));
    words.collect()
}

/// Every secret that the files ask for, readable by a pod's group as a mounted Secret is.
fn put_secrets(dir: &Path, mode: u32) {
    let mut params = CertificateParams::new(vec!["agentrun-admin".to_owned()]).unwrap();
    params.not_before = date_time_ymd(1975, 1, 1);
    params.not_after = date_time_ymd(4096, 1, 1);
    let key = KeyPair::generate().unwrap();
    let certificate = params.self_signed(&key).unwrap().pem();
    for (name, text) in [
        ("store.token", "store-token-0123456789"),
        ("nodes.tokens", "node-a=node-a-control-token\n"),
        ("warm-controller.token", "warm-token-0123456789"),
        ("migrator.token", "migrator-token-0123456789"),
        ("metrics-scraper.token", "scraper-token-0123456789"),
        (
            "toolkit-seal.key",
            "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
        ),
        ("tls.crt", &certificate),
        ("tls.key", &key.serialize_pem()),
        ("ca.crt", &certificate),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    }
}

fn moved(args: Vec<String>, from: &str, to: &Path) -> Vec<String> {
    args.into_iter()
        .map(|a| a.replace(from, to.to_str().unwrap()))
        .collect()
}

#[test]
fn a_pod_of_the_manifest_starts_with_the_secret_that_it_asks_for() {
    let (copy, worker) = pod_args();
    let mounted = tempfile::tempdir().unwrap();
    put_secrets(mounted.path(), 0o440);
    let copied = tempfile::tempdir().unwrap();
    let copy = moved(copy, "/run/secrets-in", mounted.path());
    let output = admin(&moved(copy, POD_SECRETS, copied.path()));
    assert!(output.status.success(), "{output:?}");
    let said = String::from_utf8(output.stdout).unwrap();
    assert!(said.contains("migrator.token") && !said.contains("0123456789"));

    // Told by hand, for the shipped arguments start a worker.
    let mut check = moved(worker.clone(), POD_SECRETS, copied.path());
    check.push("--check=full".to_owned());
    let output = admin(&check);
    assert!(output.status.success(), "{output:?}");

    let start = || admin(&check);
    let public = ["tls.crt", "ca.crt"];
    assert_eq!(
        refuses_each_spoiled_secret(copied.path(), &public, start),
        7
    );
    // The mounted Secret itself is no secret file, and one that is missing is named.
    let mut check = moved(worker, POD_SECRETS, mounted.path());
    check.push("--check=full".to_owned());
    assert!(!admin(&check).status.success());
    std::fs::remove_file(copied.path().join("migrator.token")).unwrap();
    let mut check = moved(pod_args().1, POD_SECRETS, copied.path());
    check.push("--check=full".to_owned());
    let output = admin(&check);
    assert!(!output.status.success());
    let said = [output.stdout, output.stderr].concat();
    assert!(String::from_utf8(said).unwrap().contains("migrator.token"));
}

#[test]
fn the_unit_starts_with_the_flags_of_its_example() {
    let secrets = tempfile::tempdir().unwrap();
    put_secrets(secrets.path(), 0o400);
    assert!(unit_args("ExecStartPre").contains(&"--check".to_owned()));
    let output = admin(&unit_args("ExecStartPre"));
    assert!(output.status.success(), "{output:?}");
    let mut start = moved(unit_args("ExecStart"), HOST_SECRETS, secrets.path());
    assert!(!start.iter().any(|a| a.starts_with("--check")));
    start.push("--check=full".to_owned());
    let output = admin(&start);
    assert!(output.status.success(), "{output:?}");
}
