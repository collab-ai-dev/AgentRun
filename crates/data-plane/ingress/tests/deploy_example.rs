//! The files an operator starts the ingress from: the example, the manifest and the unit. Each is
//! refused for its placeholders alone, names paths that its pod or unit really has, and passes
//! flags that the binary takes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use agentrun_dp_ingress::{IngressConfig, descriptors_needed};
use agentrun_ticket::{KeyId, TicketIssuer};
use serde_json::Value;

const EXAMPLE: &str = include_str!("../../../../deploy/ingress.example.toml");
const MANIFEST: &str = include_str!("../../../../deploy/kubernetes/data-plane/ingress.yaml");
const UNIT: &str = include_str!("../../../../deploy/systemd/agentrun-ingress.service");
const ACCOUNT: &str = include_str!("../../../../deploy/systemd/agentrun-ingress.sysusers.conf");
/// The all-zero key the files ship: a point of small order, which the ingress refuses at start.
const PLACEHOLDER: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const PROXIES: &str = "REPLACE: the pod network of the ingress controller";

fn parse(text: &str) -> Option<IngressConfig> {
    IngressConfig::parse(text, Path::new("ingress.toml")).ok()
}

fn key() -> String {
    TicketIssuer::new(KeyId::parse("cell-a-1").unwrap(), &[7; 32])
        .issuer_key()
        .public_key_text()
}

fn ingress(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agentrun-ingress"))
        .args(args)
        .output()
        .unwrap()
}

/// Runs the shipped arguments with `--check`, over a file of this test.
fn check(args: Vec<String>, shipped: &str, config: &str) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("ingress.toml");
    std::fs::write(&file, config).unwrap();
    let mut args: Vec<String> = args
        .into_iter()
        .map(|a| a.replace(shipped, file.to_str().unwrap()))
        .collect();
    if !args.iter().any(|a| a == "--check") {
        args.push("--check".to_owned());
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = ingress(&args);
    assert!(output.status.success(), "{args:?}: {output:?}");
}

/// A host whose limit of open files is below what the settings need: the start names the setting to
/// change, and a check only warns, for the limit is the service's and not the shell's.
#[test]
fn a_start_needs_its_descriptors() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("ingress.toml");
    std::fs::write(&file, filled_config()).unwrap();
    let limited = |extra: &str| {
        let script = format!("ulimit -n 1024 && exec \"$0\" --config \"$1\" {extra}");
        Command::new("sh")
            .args(["-c", &script, env!("CARGO_BIN_EXE_agentrun-ingress")])
            .arg(&file)
            .output()
            .unwrap()
    };
    let said = |output: &Output| {
        String::from_utf8_lossy(&[output.stdout.as_slice(), &output.stderr].concat()).into_owned()
    };
    let checked = limited("--check");
    assert!(checked.status.success(), "{checked:?}");
    assert!(
        said(&checked).contains("max_client_connections"),
        "{checked:?}"
    );
    let started = limited("");
    assert!(!started.status.success(), "{started:?}");
    let need = descriptors_needed(32_768, 16_384).to_string();
    let said = said(&started);
    assert!(
        said.contains(&need) && said.contains("max_client_connections"),
        "{said}"
    );
}

#[test]
fn the_example_is_refused_for_its_placeholder_key_alone() {
    assert_eq!(EXAMPLE.matches(PLACEHOLDER).count(), 1);
    assert!(parse(EXAMPLE).is_none());
    let config = parse(&EXAMPLE.replace(PLACEHOLDER, &key())).unwrap();
    assert_eq!(config.key_set().unwrap().len(), 1);
    assert!(config.scheme().is_ok());
    assert_eq!(config.control_plane.endpoints.len(), 2);
    assert!(config.tls.is_some());
    assert!(
        config
            .metrics
            .settings()
            .unwrap()
            .is_some_and(|export| export.exit_snapshot)
    );
}

/// The object of a kind in the manifest.
fn object(kind: &str) -> Value {
    serde_saphyr::from_multiple::<Value>(MANIFEST)
        .unwrap()
        .into_iter()
        .find(|o| o["kind"] == kind)
        .unwrap_or_else(|| panic!("no {kind}"))
}

fn pod() -> Value {
    object("Deployment")["spec"]["template"]["spec"].clone()
}

fn shipped_config() -> String {
    let config = object("ConfigMap");
    config["data"]["ingress.toml"].as_str().unwrap().to_owned()
}

fn filled_config() -> String {
    shipped_config()
        .replace(PLACEHOLDER, &key())
        .replace(PROXIES, "10.0.0.0/8")
}

fn args(container: &Value) -> Vec<String> {
    let args = container["args"].as_array().unwrap();
    args.iter()
        .map(|a| a.as_str().unwrap().to_owned())
        .collect()
}

/// The path at which a container mounts a volume, and whether it may write there.
fn mount(container: &Value, volume: &str) -> Option<(PathBuf, bool)> {
    let mounts = container["volumeMounts"].as_array().unwrap();
    let mount = mounts.iter().find(|m| m["name"] == volume)?;
    let path = PathBuf::from(mount["mountPath"].as_str().unwrap());
    Some((path, mount["readOnly"] != true))
}

#[test]
fn the_manifest_is_refused_for_its_placeholders_alone() {
    let shipped = shipped_config();
    assert!(parse(&shipped).is_none());
    assert!(parse(&shipped.replace(PLACEHOLDER, &key())).is_none());
    assert!(parse(&shipped.replace(PROXIES, "10.0.0.0/8")).is_none());
    let filled = filled_config();
    assert!(parse(&filled).is_some());
    let args = args(&pod()["containers"][0]);
    check(args, "/etc/agentrun-ingress/ingress.toml", &filled);
}

/// The metrics listener of a pod is one that other pods reach: without the scraper's token file the
/// process does not start, unless the flags say that the metrics are open.
#[test]
fn metrics_that_other_hosts_reach_need_a_token_or_a_word() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("ingress.toml");
    std::fs::write(&file, filled_config()).unwrap();
    let config = format!("--config={}", file.display());
    let token = "--metrics-token-file=/run/agentrun-ingress/secrets/metrics-scraper.token";
    let shipped = args(&pod()["containers"][0]);
    assert!(shipped.iter().any(|a| a == token), "{shipped:?}");
    let exposed = "--metrics-listen=0.0.0.0:2681";
    assert!(shipped.iter().any(|a| a == exposed), "{shipped:?}");
    let refused = ingress(&[&config, exposed, "--check"]);
    assert!(!refused.status.success());
    let said = String::from_utf8(refused.stderr).unwrap();
    assert!(said.contains("no token file"), "{said}");
    for allowed in [&[exposed, "--metrics-open"][..], &[exposed, token], &[]] {
        let mut args = vec![&*config, "--check"];
        args.extend(allowed);
        let output = ingress(&args);
        assert!(output.status.success(), "{output:?}");
    }
    let both = ingress(&[&config, exposed, token, "--metrics-open", "--check"]);
    assert!(!both.status.success());
}

#[test]
fn the_manifest_mounts_every_path_its_configuration_names() {
    let config = parse(&filled_config()).unwrap();
    let pod = pod();
    let main = &pod["containers"][0];
    let copy = &pod["initContainers"][0];

    let (secrets, writable) = mount(main, "secrets").unwrap();
    assert!(!writable);
    let tls = config.tls.unwrap();
    for path in [
        &config.metadata_key_file,
        &config.control_plane.service_token_file,
        &tls.certificate,
        &tls.key,
        &tls.ca,
    ] {
        assert_eq!(path.parent(), Some(&*secrets), "{}", path.display());
    }
    let (state, writable) = mount(main, "state").unwrap();
    assert!(writable);
    assert_eq!(config.control_plane.node_table_file.parent(), Some(&*state));

    // The Secret itself is the init container's, whose arguments name both of its mounts.
    assert!(mount(main, "secrets-in").is_none());
    let (from, _) = mount(copy, "secrets-in").unwrap();
    let (into, writable) = mount(copy, "secrets").unwrap();
    assert!(writable);
    assert_eq!(
        args(copy),
        [
            format!("--install-secrets={}", from.display()),
            format!("--into={}", into.display()),
        ]
    );
    assert_eq!(copy["image"], main["image"]);
    let volumes = pod["volumes"].as_array().unwrap();
    let secrets = volumes.iter().find(|v| v["name"] == "secrets").unwrap();
    assert_eq!(secrets["emptyDir"]["medium"], "Memory");
}

#[test]
fn the_manifest_waits_for_a_whole_stop() {
    let config = parse(&filled_config()).unwrap();
    let bounds = config.stop_bounds();
    let pod = pod();
    let main = &pod["containers"][0];
    let listener = main["ports"].as_array().unwrap()[0].clone();
    assert_eq!(listener["name"], "public");
    assert_eq!(listener["containerPort"], config.listen.port());

    let stop = bounds.lame_duck.as_secs() + bounds.drain.as_secs() + 3;
    assert!(pod["terminationGracePeriodSeconds"].as_u64().unwrap() > stop);
    let noticed = |probe: &str, path: &str| {
        let probe = &main[probe];
        assert_eq!(probe["httpGet"]["path"], path);
        assert_eq!(probe["httpGet"]["port"], "public");
        probe["periodSeconds"].as_u64().unwrap() * probe["failureThreshold"].as_u64().unwrap()
    };
    assert!(noticed("readinessProbe", "/readyz") < bounds.lame_duck.as_secs());
    assert!(noticed("livenessProbe", "/livez") > bounds.drain.as_secs() + 2);
}

fn assignments<'a>(unit: &'a str, key: &str) -> Vec<&'a str> {
    unit.lines()
        .filter_map(|line| line.strip_prefix(key)?.strip_prefix('='))
        .collect()
}

#[test]
fn the_unit_runs_the_binary_with_its_flags_and_directories() {
    let filled = EXAMPLE.replace(PLACEHOLDER, &key());
    for key in ["ExecStartPre", "ExecStart"] {
        let commands = assignments(UNIT, key);
        assert_eq!(commands.len(), 1, "{key}");
        let mut words = commands[0].split(' ');
        assert_eq!(words.next(), Some("/usr/bin/agentrun-ingress"));
        let args = words.map(str::to_owned).collect();
        check(args, "/etc/agentrun-ingress/ingress.toml", &filled);
    }
    let config = parse(&filled).unwrap();
    let state = Path::new("/var/lib").join(assignments(UNIT, "StateDirectory")[0]);
    assert!(config.control_plane.node_table_file.starts_with(state));
    let bounds = config.stop_bounds();
    let stop = bounds.lame_duck.as_secs() + bounds.drain.as_secs() + 3;
    let timeout = assignments(UNIT, "TimeoutStopSec")[0];
    assert!(timeout.trim_end_matches('s').parse::<u64>().unwrap() > stop);
    let user = assignments(UNIT, "User")[0];
    assert!(ACCOUNT.contains(&format!("\nu {user} ")));
}

/// The init container's command, over a directory as a kubelet mounts one, with no configuration.
#[test]
fn the_secrets_of_a_pod_are_copied_before_anything_is_read() {
    let mounted = tempfile::tempdir().unwrap();
    let version = mounted.path().join("..2026");
    std::fs::create_dir(&version).unwrap();
    symlink("..2026", mounted.path().join("..data")).unwrap();
    let put = |name: &str, bytes: &[u8]| {
        let path = version.join(name);
        std::fs::write(&path, bytes).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o440)).unwrap();
        let _ = symlink(Path::new("..data").join(name), mounted.path().join(name));
    };
    put("service.token", b"a-secret-token");
    let into = tempfile::tempdir().unwrap();
    let run = || {
        let from = format!("--install-secrets={}", mounted.path().display());
        ingress(&[&from, &format!("--into={}", into.path().display())])
    };
    for _ in 0..2 {
        let output = run();
        assert!(output.status.success(), "{output:?}");
        let said = String::from_utf8(output.stdout).unwrap();
        assert!(said.contains("service.token"));
        assert!(!said.contains("a-secret-token"));
        let copy = into.path().join("service.token");
        assert_eq!(
            agentrun_secret_file::read_secret_file(&copy).unwrap(),
            b"a-secret-token"
        );
    }
    put("ca.crt", &vec![b'c'; 1024 * 1024 + 1]);
    assert!(!run().status.success());
    assert!(!into.path().join("ca.crt").exists());
    assert!(!ingress(&["--install-secrets=/x"]).status.success());
}
