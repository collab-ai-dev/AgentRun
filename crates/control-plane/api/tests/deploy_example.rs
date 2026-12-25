//! The files an operator starts an API server from. The example, which every managed-cell drill
//! builds its file from, parses and checks as it stands, and so does a migration drill's edit of it.
//! The manifest is refused for its placeholders alone, and the binary reads every file that it names
//! once the pod's first container has put it there.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use agentrun_cp_api::config::{RateMode, ServerConfig};
use agentrun_secret_file::test_support::refuses_each_spoiled_secret;
use rcgen::{CertificateParams, KeyPair, date_time_ymd};
use serde_json::Value as Json;
use toml::Value;

const EXAMPLE: &str = include_str!("../../../../deploy/api-server.example.toml");
const MANIFEST: &str = include_str!("../../../../deploy/kubernetes/control-plane/api-server.yaml");
const UNIT: &str = include_str!("../../../../deploy/systemd/agentrun-api-server.service");
const CONFIG: &str = "/etc/agentrun-api-server/api-server.toml";
const POD_SECRETS: &str = "/run/agentrun-api-server/secrets";
/// What an operator has to state, and what the server says while it does not.
const PLACEHOLDERS: [(&str, &str); 2] = [
    (
        "REPLACE: the https URL by which clients reach this API",
        "api_server.public_endpoint",
    ),
    (
        "REPLACE: the https URL by which clients reach the public ingress",
        "api_server.ingress_endpoint",
    ),
];

#[test]
fn the_api_server_s_deploy_example_parses_and_checks() {
    let config = ServerConfig::parse(EXAMPLE).unwrap();
    config.check().unwrap();
    assert_eq!(config.api_server.replica_id, "api-0");
    assert_eq!(config.tenants.len(), 1);
    assert_eq!(config.tenants[0].name, "accept01");
    assert_eq!(config.nodes.len(), 1);
    assert!(config.redis.is_some());
    assert!(config.transport().is_ok());
    // A copied cell serves the e2b facade, and its tenant's rate limits count in shadow.
    assert!(config.e2b.is_some());
    assert_eq!(
        config.tenants[0].rate_limits.as_ref().map(|r| r.mode),
        Some(RateMode::Shadow)
    );
    assert!(
        config
            .metrics
            .settings()
            .unwrap()
            .is_some_and(|export| export.exit_snapshot)
    );
    // A copied cell offers migration: the section states every setting.
    assert!(
        config
            .migration
            .as_ref()
            .unwrap()
            .settings()
            .unwrap()
            .is_some()
    );
}

/// The network the example offers in a comment is one a cell takes.
#[test]
fn the_example_s_default_network_checks() {
    let text = EXAMPLE.replace("\n# default_network = ", "\ndefault_network = ");
    assert_ne!(text, EXAMPLE);
    let config = ServerConfig::parse(&text).unwrap();
    config.check().unwrap();
    assert!(config.api_server.default_network.is_some());
}

/// The example with each `key = from` line of its own set to `key = to`.
fn edited(edits: &[(&str, &str, &str)]) -> String {
    let mut text = EXAMPLE.to_owned();
    for (key, from, to) in edits {
        let line = format!("\n{key} = {from}\n");
        assert_eq!(text.matches(&line).count(), 1, "{key}");
        text = text.replace(&line, &format!("\n{key} = {to}\n"));
    }
    text
}

#[test]
fn a_drill_s_migration_edit_of_the_example_checks() {
    // A stop that ends within a minute, with and without the memory rounds.
    for rounds in ["8", "0"] {
        let text = edited(&[("stop_timeout_secs", "120", "20"), ("rounds", "8", rounds)]);
        let config = ServerConfig::parse(&text).unwrap();
        config.check().unwrap();
        let settings = config
            .migration
            .as_ref()
            .unwrap()
            .settings()
            .unwrap()
            .unwrap();
        assert_eq!(settings.stop_timeout_secs, 20);
        assert_eq!(settings.rounds.to_string(), rounds);
    }
}

fn object(kind: &str) -> Json {
    let objects = serde_saphyr::from_multiple::<Json>(MANIFEST).unwrap();
    objects.into_iter().find(|o| o["kind"] == kind).unwrap()
}

fn shipped_config() -> String {
    let config = object("ConfigMap");
    config["data"]["api-server.toml"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The shipped configuration with every placeholder filled, and the node that a comment shows.
fn filled_config() -> String {
    let mut text = shipped_config();
    for (placeholder, _) in PLACEHOLDERS {
        text = text.replace(placeholder, "https://api.example.test");
    }
    text.replace("  # { node_id", "  { node_id")
}

fn args(container: &Json) -> Vec<String> {
    let args = container["args"].as_array().unwrap();
    args.iter()
        .map(|a| a.as_str().unwrap().to_owned())
        .collect()
}

fn api_server(args: &[String]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agentrun-api-server"))
        .args(args)
        .output()
        .unwrap()
}

/// The shipped Deployment runs as many replicas as both configurations say there are.
#[test]
fn the_configurations_state_the_replicas_the_manifest_runs() {
    let runs = &object("Deployment")["spec"]["replicas"];
    for text in [EXAMPLE.to_owned(), filled_config()] {
        let config = ServerConfig::parse(&text).unwrap();
        config.check().unwrap();
        assert_eq!(u64::from(config.placement.replicas), *runs);
    }
}

#[test]
fn the_manifest_is_refused_for_its_placeholders_alone() {
    for (missing, setting) in PLACEHOLDERS {
        let mut text = shipped_config();
        for (placeholder, _) in PLACEHOLDERS {
            if placeholder != missing {
                text = text.replace(placeholder, "https://api.example.test");
            }
        }
        let refused = ServerConfig::parse(&text).and_then(|config| config.check());
        assert!(refused.unwrap_err().to_string().contains(setting));
    }
    let config = ServerConfig::parse(&filled_config()).unwrap();
    config.check().unwrap();
    assert_eq!((config.tenants.len(), config.nodes.len()), (1, 1));
}

/// Every secret that the shipped configuration names, by its file's name.
fn put_secrets(dir: &Path, mode: u32) {
    let mut params = CertificateParams::new(vec!["agentrun-api-server".to_owned()]).unwrap();
    params.not_before = date_time_ymd(1975, 1, 1);
    params.not_after = date_time_ymd(4096, 1, 1);
    let key = KeyPair::generate().unwrap();
    let certificate = params.self_signed(&key).unwrap().pem();
    let config = filled_config();
    let secret = format!("\"{POD_SECRETS}/");
    let files = config.split(&secret).skip(1);
    let files = files.filter_map(|rest| rest.split('"').next());
    for name in files {
        let text = match name {
            "tls.crt" | "ca.crt" => certificate.clone(),
            "tls.key" => key.serialize_pem(),
            "ticket.seed" => "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".to_owned(),
            "toolkit-seal.key" => "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".to_owned(),
            other => format!("{other}-0123456789abcdef"),
        };
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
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
    let output = api_server(&copy);
    assert!(output.status.success(), "{output:?}");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("0123456789"));

    let check = |secrets: &str| {
        let config = filled_config().replace(POD_SECRETS, secrets);
        std::fs::write(at("api-server.toml"), config).unwrap();
        let args = args(&pod["containers"][0]).into_iter();
        let args = args.map(|a| a.replace(CONFIG, &at("api-server.toml")));
        api_server(&args.chain(["--check=full".to_owned()]).collect::<Vec<_>>())
    };
    let output = check(&at("copied"));
    assert!(output.status.success(), "{output:?}");
    let copied = dir.path().join("copied");
    let start = || check(&at("copied"));
    let public = ["tls.crt", "ca.crt"];
    assert_eq!(refuses_each_spoiled_secret(&copied, &public, start), 12);
    // The mounted Secret itself is no secret file, and one that is missing is named.
    assert!(!check(&at("mounted")).status.success());
    std::fs::remove_file(dir.path().join("copied/node-a-01.control")).unwrap();
    let output = check(&at("copied"));
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("node-a-01.control"));
}

/// What a stop waits for ends before the kubelet, or systemd, ends the process; a balancer that
/// asks `/readyz` as the manifest does has seen the stop before a connection is refused, and sends
/// a cell's first node to a replica that waits for one; and the boot snapshot is on the volume, or
/// in the directory, that outlives the process.
#[test]
fn a_stop_and_a_boot_have_the_time_and_the_place_they_need() {
    let shipped = ServerConfig::parse(&filled_config()).unwrap();
    let example = ServerConfig::parse(EXAMPLE).unwrap();
    let stop = |config: &ServerConfig| config.api.lame_duck_secs + config.api.stop_drain_secs + 7;
    let pod = object("Deployment")["spec"]["template"]["spec"].clone();
    assert!(pod["terminationGracePeriodSeconds"].as_u64().unwrap() > stop(&shipped));
    let of_unit = |key: &str| {
        let line = UNIT.lines().find_map(|l| l.strip_prefix(key)).unwrap();
        line.to_owned()
    };
    let timeout = of_unit("TimeoutStopSec=");
    assert!(timeout.trim_end_matches('s').parse::<u64>().unwrap() > stop(&example));

    let main = &pod["containers"][0];
    let probe = &main["readinessProbe"];
    assert_eq!(probe["httpGet"]["path"], "/readyz?exclude=nodes");
    let seen = ["periodSeconds", "failureThreshold"].map(|field| probe[field].as_u64().unwrap());
    assert!(seen[0] * seen[1] < shipped.api.lame_duck_secs);

    let snapshot = |config: &ServerConfig| config.api_server.boot_snapshot_file.clone();
    let mounts = main["volumeMounts"].as_array().unwrap();
    let state = mounts.iter().find(|m| m["name"] == "state").unwrap();
    assert!(state["readOnly"].is_null());
    let state = Path::new(state["mountPath"].as_str().unwrap());
    assert!(snapshot(&shipped).starts_with(state));
    let state = Path::new("/var/lib").join(of_unit("StateDirectory="));
    assert!(snapshot(&example).starts_with(state));
}

#[test]
fn the_unit_passes_flags_that_the_binary_takes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("api-server.toml");
    std::fs::write(&file, EXAMPLE).unwrap();
    for key in ["ExecStartPre=", "ExecStart="] {
        let command = UNIT.lines().find_map(|l| l.strip_prefix(key)).unwrap();
        let mut words = command.split(' ');
        assert_eq!(words.next(), Some("/usr/bin/agentrun-api-server"));
        let mut args: Vec<String> = words
            .map(|w| w.replace(CONFIG, file.to_str().unwrap()))
            .collect();
        if key == "ExecStart=" {
            args.push("--check".to_owned());
        }
        assert!(args.contains(&"--check".to_owned()));
        let output = api_server(&args);
        assert!(output.status.success(), "{output:?}");
    }
}

/// Every setting under `value`, by its path. An element of a list goes by its place in it.
fn settings(value: &Value, at: &str, found: &mut Vec<String>) {
    let below = |key: &str| match at {
        "" => key.to_owned(),
        at => format!("{at}.{key}"),
    };
    match value {
        Value::Table(table) => {
            for (key, value) in table {
                settings(value, &below(key), found);
            }
        }
        Value::Array(items) if items.iter().all(Value::is_table) => {
            for (place, value) in items.iter().enumerate() {
                settings(value, &below(&place.to_string()), found);
            }
        }
        _ => found.push(at.to_owned()),
    }
}

/// Other values a setting may have: one of them parses.
fn others(value: &Value) -> Vec<Value> {
    match value {
        Value::Integer(n) => vec![Value::Integer(n + 1)],
        Value::Float(n) => vec![Value::Float(n + 1.0)],
        Value::Boolean(on) => vec![Value::Boolean(!on)],
        Value::String(text) => [
            "enforced",
            "local_rate_limit",
            "off",
            "hardware",
            "none",
            "0.0.0.0:9443",
            "optional",
        ]
        .into_iter()
        .map(str::to_owned)
        .chain([format!("{text}x")])
        .map(Value::String)
        .rev()
        .collect(),
        other => panic!("another kind of setting: {other}"),
    }
}

fn at<'a>(document: &'a mut Value, path: &str) -> &'a mut Value {
    path.split('.')
        .fold(document, |value, key| match key.parse::<usize>() {
            Ok(place) => &mut value[place],
            Err(_) => &mut value[key],
        })
}

/// Whether a reload applies the setting at `path`.
fn reloads(path: &str) -> bool {
    let secret = path.ends_with("_file")
        && !["tls.", "metrics.", "api_server."]
            .iter()
            .any(|section| path.starts_with(section));
    secret
        || path == "placement.replicas"
        || ["tenants.", "nodes.", "ticket."]
            .iter()
            .any(|section| path.starts_with(section))
}

/// A reload applies each setting or refuses to: none is taken and left without effect.
#[test]
fn a_reload_applies_or_names_every_setting_of_the_example() {
    let running = ServerConfig::parse(EXAMPLE).unwrap();
    let document: Value = toml::from_str(EXAMPLE).unwrap();
    let mut paths = Vec::new();
    settings(&document, "", &mut paths);
    assert!(paths.len() > 100, "{}", paths.len());
    for path in &paths {
        let mut document = document.clone();
        let held = at(&mut document, path).clone();
        let next: ServerConfig = others(&held)
            .into_iter()
            .find_map(|other| {
                *at(&mut document, path) = other;
                document.clone().try_into().ok()
            })
            .unwrap_or_else(|| panic!("{path} takes no other value"));
        match next.reloadable_from(&running) {
            Ok(()) => assert!(reloads(path), "{path} is taken and does nothing"),
            // A tenant under another name is one that is gone.
            Err(_) if path == "tenants.0.name" => {}
            Err(error) => {
                assert!(!reloads(path), "{path}: {error}");
                assert!(error.to_string().contains(path.as_str()), "{path}: {error}");
            }
        }
    }
}
