//! The files an operator starts the gateway from: the example, the manifest and the unit. Each is
//! refused for its placeholders alone, names paths that its pod or unit really has, and passes
//! flags that the binary takes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::process::{Command, Output};

use agentrun_dp_desktop_gateway::{FileSettings, Settings};
use serde_json::Value;

const EXAMPLE: &str = include_str!("../../../../deploy/desktop-gateway.example.toml");
const MANIFEST: &str =
    include_str!("../../../../deploy/kubernetes/data-plane/desktop-gateway.yaml");
const UNIT: &str = include_str!("../../../../deploy/systemd/agentrun-desktop-gateway.service");
const CONTAINERFILE: &str = include_str!("../../../../deploy/container/Containerfile");
const SHIPPED: &str = "/etc/agentrun-desktop-gateway/gateway.toml";

fn settings(text: &str) -> Result<Settings, String> {
    let file = FileSettings::parse(text).map_err(|error| error.to_string())?;
    file.settle().map_err(|error| error.to_string())
}

/// Runs the shipped arguments with `--check`, over a page and an authority of this test.
fn check(args: Vec<String>, config: &str) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).display().to_string();
    std::fs::create_dir(path("page")).unwrap();
    std::fs::write(path("page/index.html"), "<!doctype html>").unwrap();
    let key = rcgen::KeyPair::generate().unwrap();
    let mut ca = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    std::fs::write(path("ca.pem"), ca.self_signed(&key).unwrap().pem()).unwrap();
    let here = settings(config).unwrap();
    let config = config
        .replace(&here.assets_dir.display().to_string(), &path("page"))
        .replace(
            &here.owner_ca_file.unwrap().display().to_string(),
            &path("ca.pem"),
        );
    std::fs::write(path("gateway.toml"), config).unwrap();
    let mut args: Vec<String> = args
        .into_iter()
        .map(|arg| arg.replace(SHIPPED, &path("gateway.toml")))
        .collect();
    if !args.iter().any(|arg| arg == "--check") {
        args.push("--check".to_owned());
    }
    Command::new(env!("CARGO_BIN_EXE_agentrun-desktop-gateway"))
        .args(args)
        .output()
        .unwrap()
}

fn passes(args: Vec<String>, config: &str) {
    let output = check(args.clone(), config);
    assert!(output.status.success(), "{args:?}: {output:?}");
}

/// The example says what holds without it, and names every key.
#[test]
fn the_example_holds_the_values_that_hold_without_it() {
    let example = settings(EXAMPLE).unwrap();
    let least = "browser_origin = \"https://desktop.example.net\"\n\
                 owner_endpoints = [\"https://node-a-01.example.net:8443\"]\n\
                 assets_dir = \"/usr/share/agentrun-desktop\"\n";
    let standard = settings(least).unwrap();
    assert_eq!(example.limits, standard.limits);
    assert_eq!(example.stop, standard.stop);
    assert_eq!(example.listen, standard.listen);
    assert_eq!(example.metrics_listen, standard.metrics_listen);
    assert_eq!(example.assets_dir, standard.assets_dir);
    assert_eq!(example.owners.read().unwrap().unwrap().len(), 2);

    // The other source of the owners, as the comment writes it.
    let table = "owner_table_file = \"/var/lib/agentrun-ingress/nodes.json\"";
    assert!(EXAMPLE.contains(table));
    let (before, after) = EXAMPLE.split_once("owner_endpoints = [").unwrap();
    let (_, after) = after.split_once(']').unwrap();
    let with_table = settings(&format!("{before}{table}{after}")).unwrap();
    assert!(with_table.owners.table().is_some());
}

/// The object of a kind in the manifest.
fn object(kind: &str) -> Value {
    serde_saphyr::from_multiple::<Value>(MANIFEST)
        .unwrap()
        .into_iter()
        .find(|object| object["kind"] == kind)
        .unwrap_or_else(|| panic!("no {kind}"))
}

fn container<'a>(pod: &'a Value, name: &str) -> &'a Value {
    let containers = pod["containers"].as_array().unwrap();
    containers.iter().find(|c| c["name"] == name).unwrap()
}

fn seconds(value: &Value) -> u64 {
    value.as_u64().unwrap()
}

#[test]
fn the_manifest_is_refused_for_its_placeholders_alone() {
    let config = object("ConfigMap");
    let shipped = config["data"]["gateway.toml"].as_str().unwrap();
    assert_eq!(shipped.matches("\"REPLACE: ").count(), 2);
    let refused = settings(shipped).unwrap_err();
    assert!(refused.contains("browser_origin"), "{refused}");
    let half = shipped.replacen("\"REPLACE: ", "\"", 1);
    let refused = settings(&half).unwrap_err();
    assert!(refused.contains("owner_endpoints"), "{refused}");

    let filled = shipped.replace("\"REPLACE: ", "\"");
    let settings = settings(&filled).unwrap();
    let pod = object("Deployment")["spec"]["template"]["spec"].clone();
    let gateway = container(&pod, "gateway");
    let args = gateway["args"].as_array().unwrap();
    let args = args.iter().map(|arg| arg.as_str().unwrap().to_owned());
    passes(args.collect(), &filled);

    // Every file that the settings and the proxy name is one that the pod mounts.
    let mounts = |container: &Value| {
        let mounts = container["volumeMounts"].as_array().unwrap().clone();
        mounts
            .into_iter()
            .map(|m| m["mountPath"].as_str().unwrap().to_owned())
    };
    let is_mounted =
        |container: &Value, path: &Path| mounts(container).any(|m| path.starts_with(m));
    assert!(is_mounted(
        gateway,
        settings.owner_ca_file.as_ref().unwrap()
    ));
    assert!(is_mounted(gateway, Path::new(SHIPPED)));
    // The page is in the image: nothing mounts it.
    let (_, stage) = CONTAINERFILE
        .split_once("AS agentrun-desktop-gateway\n")
        .unwrap();
    let page = settings.assets_dir.to_str().unwrap();
    assert!(!is_mounted(gateway, &settings.assets_dir));
    assert!(stage.contains(&format!("COPY agentrun-desktop {page}/\n")));
    let proxy = container(&pod, "proxy");
    let nginx = config["data"]["nginx.conf"].as_str().unwrap();
    for line in nginx
        .lines()
        .filter(|line| line.contains("ssl_certificate"))
    {
        let path = line
            .trim()
            .trim_end_matches(';')
            .split(' ')
            .next_back()
            .unwrap();
        assert!(is_mounted(proxy, Path::new(path)), "{line}");
    }

    // The probes reach the health routes, which the pod's loopback would hide.
    assert!(settings.metrics_listen.ip().is_unspecified());
    let metrics = &gateway["ports"][0];
    assert_eq!(metrics["containerPort"], settings.metrics_listen.port());
    let noticed = |probe: &str, path: &str| {
        let probe = &gateway[probe];
        assert_eq!(probe["httpGet"]["path"], path);
        assert_eq!(probe["httpGet"]["port"], metrics["name"]);
        seconds(&probe["periodSeconds"]) * seconds(&probe["failureThreshold"])
    };
    let stop = settings.stop;
    assert!(noticed("readinessProbe", "/readyz") < stop.lame_duck.as_secs());
    noticed("livenessProbe", "/livez");

    // The proxy goes after the last session, and the pod's time is longer than both.
    let whole = (stop.lame_duck + stop.drain + stop.close).as_secs();
    let proxy_waits = proxy["lifecycle"]["preStop"]["exec"]["command"][1]
        .as_str()
        .unwrap();
    let proxy_waits: u64 = proxy_waits.parse().unwrap();
    assert!(proxy_waits > whole);
    assert!(seconds(&pod["terminationGracePeriodSeconds"]) > proxy_waits);
}

/// What a wrong proxy breaks: the upgrade, the browser's silence, and the kept connections.
#[test]
fn the_proxys_times_fit_the_gateways() {
    let config = object("ConfigMap");
    let nginx = config["data"]["nginx.conf"].as_str().unwrap();
    let secs = |key: &str| {
        let line = nginx.lines().find_map(|line| line.trim().strip_prefix(key));
        let value = line.unwrap_or_else(|| panic!("no {key}")).trim();
        value.trim_end_matches("s;").parse::<u64>().unwrap()
    };
    let silence = settings(EXAMPLE).unwrap().limits.silence.as_secs();
    assert!(secs("proxy_read_timeout") > silence);
    assert!(secs("proxy_send_timeout") > silence);
    // The gateway keeps an idle connection for 75 s.
    assert!(secs("keepalive_timeout") < 75);
    let (_, socket) = nginx.split_once("location = /connect {").unwrap();
    let (socket, _) = socket.split_once('}').unwrap();
    for directive in [
        "proxy_set_header Upgrade $http_upgrade;",
        "proxy_set_header Connection \"upgrade\";",
        "proxy_set_header X-Forwarded-For $remote_addr;",
        "proxy_buffering off;",
    ] {
        assert!(socket.contains(directive), "{directive}");
    }
    assert!(!nginx.contains("Origin"), "the browser's own passes");
}

fn assignments<'a>(unit: &'a str, key: &str) -> Vec<&'a str> {
    unit.lines()
        .filter_map(|line| line.strip_prefix(key)?.strip_prefix('='))
        .collect()
}

#[test]
fn the_unit_runs_the_binary_with_its_flags_and_waits_for_a_stop() {
    for key in ["ExecStartPre", "ExecStart"] {
        let commands = assignments(UNIT, key);
        assert_eq!(commands.len(), 1, "{key}");
        let mut words = commands[0].split(' ');
        assert_eq!(words.next(), Some("/usr/bin/agentrun-desktop-gateway"));
        passes(words.map(str::to_owned).collect(), EXAMPLE);
    }
    let stop = settings(EXAMPLE).unwrap().stop;
    let timeout = assignments(UNIT, "TimeoutStopSec")[0];
    let timeout: u64 = timeout.trim_end_matches('s').parse().unwrap();
    assert!(timeout > (stop.lame_duck + stop.drain + stop.close).as_secs());
}
