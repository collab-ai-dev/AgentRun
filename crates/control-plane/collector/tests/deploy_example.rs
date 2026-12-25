//! The files an operator starts the collector from: the example, the manifest and the unit. Each
//! parses as it stands and runs dry, and the binary reads every file that they name once a pod's
//! first container, or an operator, has put it there.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use agentrun_cp_collector::{CollectorConfig, Mode};
use agentrun_secret_file::test_support::refuses_each_spoiled_secret;
use rcgen::{CertificateParams, KeyPair, date_time_ymd};
use serde_json::Value;

const EXAMPLE: &str = include_str!("../../../../deploy/collector.example.toml");
const MANIFEST: &str = include_str!("../../../../deploy/kubernetes/control-plane/collector.yaml");
const UNIT: &str = include_str!("../../../../deploy/systemd/agentrun-collector.service");
const CONFIG: &str = "/etc/agentrun-collector/collector.toml";
const POD_SECRETS: &str = "/run/agentrun-collector/secrets";

fn collector(args: &[String]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agentrun-collector"))
        .args(args)
        .output()
        .unwrap()
}

fn object(kind: &str) -> Value {
    let objects = serde_saphyr::from_multiple::<Value>(MANIFEST).unwrap();
    objects.into_iter().find(|o| o["kind"] == kind).unwrap()
}

fn shipped_config() -> String {
    let config = object("ConfigMap");
    config["data"]["collector.toml"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn args(container: &Value) -> Vec<String> {
    let args = container["args"].as_array().unwrap();
    args.iter()
        .map(|a| a.as_str().unwrap().replace("$(POD_NAME)", "pod-0"))
        .collect()
}

/// Every secret that the manifest asks for.
fn put_secrets(dir: &Path, mode: u32) {
    let mut params = CertificateParams::new(vec!["agentrun-collector".to_owned()]).unwrap();
    params.not_before = date_time_ymd(1975, 1, 1);
    params.not_after = date_time_ymd(4096, 1, 1);
    let key = KeyPair::generate().unwrap();
    let certificate = params.self_signed(&key).unwrap().pem();
    for (name, text) in [
        ("store.token", "store-token-0123456789"),
        ("nodes.tokens", "node-a=node-a-control-token\n"),
        ("metrics-scraper.token", "scraper-token-0123456789"),
        (
            "origin-credentials",
            r#"{"Version": 1, "AccessKeyId": "origin-key-0123456789", "SecretAccessKey": "origin-secret-0123456789"}"#,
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

#[test]
fn the_example_and_the_manifest_parse_and_run_dry() {
    for (text, origin) in [
        (EXAMPLE.to_owned(), "cell-a-primary"),
        (shipped_config(), "primary"),
    ] {
        let config = CollectorConfig::parse(&text, Path::new("collector.toml")).unwrap();
        assert_eq!(config.collector.mode, Mode::DryRun);
        assert_eq!(config.origin.id(), origin);
        assert!(config.tls.is_some());
    }
}

#[test]
fn a_pod_of_the_manifest_starts_with_the_secret_that_it_asks_for() {
    let deployment = object("Deployment");
    let pod = &deployment["spec"]["template"]["spec"];
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name).display().to_string();
    for name in ["mounted", "copied"] {
        std::fs::create_dir(at(name)).unwrap();
    }
    put_secrets(&dir.path().join("mounted"), 0o440);
    let copy: Vec<String> = args(&pod["initContainers"][0])
        .into_iter()
        .map(|a| a.replace("/run/secrets-in", &at("mounted")))
        .map(|a| a.replace(POD_SECRETS, &at("copied")))
        .collect();
    let output = collector(&copy);
    assert!(output.status.success(), "{output:?}");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("0123456789"));

    let check = |secrets: &str| {
        let config = shipped_config().replace(POD_SECRETS, secrets);
        std::fs::write(at("collector.toml"), config).unwrap();
        let args = args(&pod["containers"][0]).into_iter();
        let args = args.map(|a| a.replace(CONFIG, &at("collector.toml")));
        collector(&args.chain(["--check=full".to_owned()]).collect::<Vec<_>>())
    };
    let output = check(&at("copied"));
    assert!(output.status.success(), "{output:?}");
    let copied = dir.path().join("copied");
    let start = || check(&at("copied"));
    let public = ["tls.crt", "ca.crt"];
    assert_eq!(refuses_each_spoiled_secret(&copied, &public, start), 5);
    // The mounted Secret itself is no secret file, and one that is missing is named.
    assert!(!check(&at("mounted")).status.success());
    std::fs::remove_file(dir.path().join("copied/nodes.tokens")).unwrap();
    let output = check(&at("copied"));
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("nodes.tokens"));
}

#[test]
fn the_unit_passes_flags_that_the_binary_takes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("collector.toml");
    std::fs::write(&file, EXAMPLE).unwrap();
    for key in ["ExecStartPre=", "ExecStart="] {
        let command = UNIT.lines().find_map(|l| l.strip_prefix(key)).unwrap();
        let mut words = command.split(' ');
        assert_eq!(words.next(), Some("/usr/bin/agentrun-collector"));
        let mut args: Vec<String> = words
            .map(|w| w.replace(CONFIG, file.to_str().unwrap()))
            .collect();
        if key == "ExecStart=" {
            args.push("--check".to_owned());
        }
        assert!(args.contains(&"--check".to_owned()));
        let output = collector(&args);
        assert!(output.status.success(), "{output:?}");
    }
}

#[test]
fn the_unit_may_write_the_origin_that_the_example_names() {
    let config: toml::Table = EXAMPLE.parse().unwrap();
    let root = Path::new(config["origin"]["root"].as_str().unwrap());
    let mut written = UNIT
        .lines()
        .filter_map(|l| l.strip_prefix("ReadWritePaths="))
        .flat_map(str::split_whitespace)
        .map(|path| path.trim_start_matches('-'));
    assert!(written.any(|path| root.starts_with(path)), "{root:?}");
}
