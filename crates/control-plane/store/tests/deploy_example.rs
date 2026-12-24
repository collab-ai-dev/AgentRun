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
const JOB: &str =
    include_str!("../../../../deploy/kubernetes/control-plane/store-maintenance.yaml");
const NIGHTLY: &str = include_str!("../../../../deploy/systemd/agentrun-store-maintenance.service");
const TIMER: &str = include_str!("../../../../deploy/systemd/agentrun-store-maintenance.timer");
const FLAGS: &str = include_str!("../../../../deploy/store.example.env");
const POD_SECRETS: &str = "/run/agentrun-store/secrets";
const HOST_SECRETS: &str = "/etc/agentrun-store";
const COPIES: &str = "/var/lib/agentrun-store-backups";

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

/// The values of `key` in a unit or an environment file.
fn values_of(text: &str, key: &str) -> Vec<String> {
    let text = text.replace("\\\n", " ");
    let of_key = |l: &str| l.strip_prefix(key)?.strip_prefix('=').map(str::to_owned);
    text.lines().filter_map(of_key).collect()
}

/// The arguments of each command of `key` in `unit`, which starts `binary`, with the flags of the
/// environment file.
fn commands_of(unit: &str, key: &str, binary: &str) -> Vec<Vec<String>> {
    let flags = ["AGENTRUN_STORE_DATABASE_FLAGS", "AGENTRUN_STORE_FLAGS"].map(|name| {
        let values = values_of(FLAGS, name);
        assert_eq!(values.len(), 1, "{name}");
        (format!("${name}"), values.concat())
    });
    let args = |command: String| {
        let mut words = command.split_whitespace();
        assert_eq!(words.next(), Some(&*format!("/usr/bin/{binary}")));
        let filled = |word: &str| {
            let flags = flags.iter().find(|(name, _)| name == word);
            let words = flags.map_or(word, |(_, flags)| flags).split_whitespace();
            words.map(str::to_owned).collect::<Vec<_>>()
        };
        words.flat_map(filled).collect()
    };
    values_of(unit, key).into_iter().map(args).collect()
}

/// The arguments of the store's one command of `key`.
fn unit_args(key: &str) -> Vec<String> {
    let mut commands = commands_of(UNIT, key, "agentrun-store");
    assert_eq!(commands.len(), 1, "{key}");
    commands.remove(0)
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

/// The nightly copy off Kubernetes is the job of the cluster: the same copy and the same drill of
/// it, in this order, over the database that the store's own unit serves.
#[test]
fn the_timer_makes_the_copy_that_the_cluster_s_job_makes() {
    let maintenance = |args: &[String]| {
        Command::new(env!("CARGO_BIN_EXE_agentrun-store-maintenance"))
            .args(args)
            .output()
            .unwrap()
    };
    let unit = commands_of(NIGHTLY, "ExecStart", "agentrun-store-maintenance");
    let [backup, drill] = &unit[..] else {
        panic!("{unit:?}");
    };
    let objects = serde_saphyr::from_multiple::<Value>(JOB).unwrap();
    let job = objects.iter().find(|o| o["kind"] == "CronJob").unwrap();
    let pod = &job["spec"]["jobTemplate"]["spec"]["template"]["spec"];
    let of_job = [&pod["initContainers"][1], &pod["containers"][0]].map(args);
    let as_unit = |arg: &String| arg.replace(POD_SECRETS, HOST_SECRETS);
    let of_job = of_job.map(|args| args.iter().map(as_unit).collect::<Vec<_>>());
    assert_eq!(*backup, of_job[0]);
    let drill_of_job: Vec<_> = of_job[1]
        .iter()
        .map(|a| a.replace("=/scratch", "=/var/tmp"))
        .collect();
    assert_eq!(*drill, drill_of_job);
    let database = &backup[..backup.iter().position(|a| a == "backup").unwrap()];
    assert!(unit_args("ExecStart").starts_with(database));

    // A run: its check, and both commands. No database server is here, so the copy is one of a
    // store of this build in a file; the drill opens no other database than the copy.
    let dir = tempfile::tempdir().unwrap();
    put_secrets(dir.path(), 0o400);
    let copies = dir.path().join("copies");
    std::fs::create_dir(&copies).unwrap();
    let here = |arg: &String| {
        arg.replace(COPIES, copies.to_str().unwrap())
            .replace(HOST_SECRETS, dir.path().to_str().unwrap())
            .replace("/var/tmp", dir.path().to_str().unwrap())
    };
    let check = commands_of(NIGHTLY, "ExecStartPre", "agentrun-store-maintenance").remove(0);
    let unchecked: Vec<_> = check.iter().filter(|a| *a != "--check").collect();
    assert!(unchecked.len() < check.len() && backup.iter().eq(unchecked));
    let output = maintenance(&check.iter().map(here).collect::<Vec<_>>());
    assert!(output.status.success(), "{output:?}");

    let file = dir.path().join("store.sqlite");
    let clock = std::sync::Arc::new(agentrun_cp_store::backend::SystemClock);
    drop(agentrun_cp_store::backend::sqlite::SqliteDatabase::open(&file, clock).unwrap());
    let mut of_file = vec![
        "--backend=sqlite".to_owned(),
        format!("--sqlite-path={}", file.display()),
    ];
    of_file.extend(backup[database.len()..].iter().map(here));
    let output = maintenance(&of_file);
    assert!(output.status.success(), "{output:?}");
    let output = maintenance(&drill.iter().map(here).collect::<Vec<_>>());
    assert!(output.status.success(), "{output:?}");

    // systemd makes the directory of the copies, and the timer starts this unit.
    let state = values_of(NIGHTLY, "StateDirectory");
    assert_eq!(state, [COPIES.trim_start_matches("/var/lib/")]);
    assert_eq!(values_of(TIMER, "OnCalendar"), ["*-*-* 03:17:00"]);
    assert_eq!(job["spec"]["schedule"], "17 3 * * *");
    assert!(
        values_of(TIMER, "Unit").is_empty(),
        "it is the one of its name"
    );
}
