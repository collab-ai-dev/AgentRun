#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use agentrun_egress::WorkerSettings;
use agentrun_identity::Uuid;
use agentrun_node::egress::WorkerVersion;
use agentrun_node_config::NodeConfiguration;
use tokio_util::sync::CancellationToken;

use super::{Versions, WorkerUnit, metrics_socket, run, version_of};
use crate::command::{Command, parse};
use crate::start::RunMode;
use crate::testkit::{node_file, notified, short_dir, wait_for};

const ID: &str = "0190f3a27c4e7d1a9a7b2f1c3d4e5f60";

fn id() -> Uuid {
    ID.parse().unwrap()
}

fn configuration() -> NodeConfiguration {
    let mut configuration = NodeConfiguration::parse(&node_file(Path::new("/srv/n"))).unwrap();
    configuration.node.data_dirs = vec!["/srv/n/system".into(), "/disk2/agentrun".into()];
    configuration.auth.admin_token_file = Some("/etc/agentrun/admin.token".into());
    configuration.network.native.net_uid = Some(990);
    configuration.network.native.workers.memory_max_mib = 128;
    configuration.network.audit.file = Some("/var/log/agentrun-net/audit.jsonl".into());
    configuration.network.deny_always_file = Some("/srv/n/system/deny.txt".into());
    configuration.network.internal_allow_file = Some("/etc/agentrun/allow.txt".into());
    configuration
}

/// The unit of [`id`]'s group, of a version whose settings `configuration` gave.
fn unit_of(configuration: &NodeConfiguration) -> crate::Result<WorkerUnit> {
    let version = WorkerVersion {
        version: "cd".repeat(32),
        binary: "ab".repeat(32),
    };
    let settings = WorkerSettings::from_network(&configuration.network);
    WorkerUnit::of(configuration, id(), &version, &settings)
}

/// What the units of the node of [`configuration`] are named by.
const NODE: &str = "077311b29f21961a";

#[test]
fn a_group_s_unit_has_the_worker_s_properties() {
    let unit = unit_of(&configuration()).unwrap();
    let simple = id().to_string();
    assert_eq!(simple, ID);
    assert_eq!(
        unit.unit,
        format!("agentrun-egress-{NODE}-{simple}.service")
    );
    assert_eq!(
        unit.worker_dir,
        PathBuf::from(format!("/srv/n/run/net/e/{simple}"))
    );
    assert_eq!(
        unit.executable,
        PathBuf::from(format!(
            "/srv/n/system/egress-workers/objects/{}/agentrund",
            "ab".repeat(32)
        ))
    );
    let properties = unit.properties();
    for wanted in [
        "User=990",
        "Restart=always",
        "RestartSec=200ms",
        "RestartPreventExitStatus=78 203 226",
        "WatchdogSec=20s",
        "TimeoutStartSec=20s",
        "TimeoutStopSec=10s",
        "StartLimitIntervalSec=0",
        "LimitNOFILE=1048576",
        "TasksMax=32",
        "MemoryMax=128M",
        "CapabilityBoundingSet=CAP_NET_RAW CAP_SYS_ADMIN CAP_NET_BIND_SERVICE",
        "AmbientCapabilities=CAP_NET_RAW CAP_SYS_ADMIN CAP_NET_BIND_SERVICE",
        "NoNewPrivileges=yes",
        "ProtectSystem=strict",
        "RestrictNamespaces=net",
        "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6",
        r#"TemporaryFileSystem="/srv/n/system":ro "/disk2/agentrun":ro"#,
        r#"BindReadOnlyPaths="/srv/n/system/egress-workers/objects" "/srv/n/system/egress-workers/versions""#,
        r#"InaccessiblePaths=-"/srv/n/ticket.seed" -"/etc/agentrun/admin.token""#,
        r#"ReadWritePaths="/var/log/agentrun-net""#,
    ] {
        assert!(
            properties.iter().any(|property| property == wanted),
            "{wanted} in {properties:#?}"
        );
    }
    assert!(
        properties
            .iter()
            .any(|property| property == &format!("ReadWritePaths=\"/srv/n/run/net/e/{simple}\""))
    );
    // A worker reads the lists of its version: the installed ones are not shown to it.
    let shown = |name: &str| properties.iter().any(|property| property.contains(name));
    assert!(!shown("deny.txt") && !shown("allow.txt"));
}

#[test]
fn a_hidden_policy_directory_is_shown_to_the_worker() {
    let mut configuration = configuration();
    let bound = |configuration: &NodeConfiguration| {
        let properties = unit_of(configuration).unwrap().properties();
        let binds = properties
            .iter()
            .filter(|p| p.starts_with("BindReadOnlyPaths="));
        binds.count()
    };
    configuration.network.native.policy_directory = Some("/etc/agentrun/policies".into());
    assert_eq!(bound(&configuration), 1);
    configuration.network.native.policy_directory = Some("/srv/n/system/policies".into());
    assert_eq!(bound(&configuration), 2);
}

/// What a service manager made of such paths in quotes was tried: a space and a percent sign
/// stay as they are, and the refused ones name another path or none.
#[test]
fn a_path_that_a_unit_cannot_name_is_refused() {
    let mut configuration = configuration();
    let mut with = |dir: &str| {
        configuration.node.system_dir = dir.into();
        unit_of(&configuration).map(|unit| unit.properties())
    };
    let spaced = with("/srv/a b%n").unwrap();
    let hidden = r#"TemporaryFileSystem="/srv/a b%n":ro "#;
    assert!(spaced.iter().any(|p| p.starts_with(hidden)), "{spaced:#?}");
    for refused in [
        "/srv/a:b",
        "/srv/a\"b",
        "/srv/a'b",
        "/srv/a\\b",
        "/srv/${HOME}",
        "/srv/a\nb",
    ] {
        assert!(with(refused).is_err(), "{refused}");
    }
}

#[test]
fn the_units_of_another_node_have_another_name() {
    let of = |dir: &str| super::unit_prefix(Path::new(dir));
    assert_eq!(of("/srv/n/system"), format!("agentrun-egress-{NODE}-"));
    assert_ne!(of("/srv/m/system"), of("/srv/n/system"));
    assert_eq!(
        super::units_of(
            "a.service loaded active running One\nb.service loaded failed failed Two\n"
        ),
        ["a.service", "b.service"]
    );
}

#[test]
fn the_unit_runs_a_real_command_form_through_systemd_run() {
    let unit = unit_of(&configuration()).unwrap();
    let args: Vec<String> = unit
        .systemd_run()
        .into_iter()
        .map(|arg| arg.into_string().unwrap())
        .collect();
    assert_eq!(
        &args[..4],
        &[
            "--quiet".to_owned(),
            "--collect".to_owned(),
            format!("--unit={}", unit.unit),
            "--service-type=notify".to_owned(),
        ]
    );
    let split = args.iter().position(|arg| arg == "--").unwrap();
    assert!(
        args[4..split]
            .iter()
            .all(|arg| arg.starts_with("--property="))
    );
    assert_eq!(args[split + 1], unit.executable.display().to_string());
    assert_eq!(
        parse(args[split + 2..].iter().cloned()).unwrap(),
        Command::Egress {
            settings: unit.settings.clone(),
            id: id(),
            socket: unit.socket.clone(),
        }
    );
}

#[test]
fn a_version_is_its_directory_or_its_digest() {
    let version = "cd".repeat(32);
    let named = PathBuf::from(format!("/v/versions/{version}/settings.json"));
    assert_eq!(version_of(&named, b"{}"), version);
    let loose = version_of(Path::new("/tmp/settings.json"), b"{}");
    assert_eq!(loose.len(), 64);
    assert_ne!(loose, version_of(Path::new("/tmp/settings.json"), b"{} "));
}

#[test]
fn a_worker_binds_its_socket_is_ready_and_stops() {
    let dir = short_dir("ew");
    let (socket, manager) = notified(dir.path());
    let settings = dir.path().join("settings.json");
    std::fs::write(&settings, WorkerSettings::default().to_json().unwrap()).unwrap();
    let management = dir.path().join("e").join("m.sock");
    let stop = CancellationToken::new();
    let running = std::thread::spawn({
        let stop = stop.clone();
        let management = management.clone();
        move || {
            run(
                &settings,
                id(),
                &management,
                manager,
                stop,
                RunMode::EMBEDDED,
            )
        }
    });
    wait_for(&socket, "READY=1");
    assert!(std::os::unix::net::UnixStream::connect(&management).is_ok());
    // Its metrics are served beside the management socket, private to its account.
    let metrics = dir.path().join("e").join("m.metrics");
    assert_eq!(metrics_socket(&management), metrics);
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &std::fs::metadata(&metrics).unwrap().permissions(),
    );
    assert_eq!(mode & 0o777, 0o600);
    let scraped = ask(&metrics, "/metrics");
    assert!(scraped.starts_with("HTTP/1.1 200"), "{scraped}");
    assert!(scraped.contains("agentrun_egress_admissions"), "{scraped}");
    assert!(
        scraped.contains("agentrun_log_events_dropped_total"),
        "{scraped}"
    );
    // So is what the worker serves, to others than the one that holds its management socket.
    let serving = ask(&metrics, "/admissions");
    let (_, serving) = serving.split_once("\r\n\r\n").unwrap();
    let serving: serde_json::Value = serde_json::from_str(serving).unwrap();
    assert_eq!(serving["worker"]["id"], ID);
    assert_eq!(serving["pid"], std::process::id());
    assert_eq!(serving["admissions"], serde_json::json!([]));
    stop.cancel();
    wait_for(&socket, "STOPPING=1");
    running.join().unwrap().unwrap();
}

/// `GET` of `target` over the Unix socket `path`: the whole answer, head and body.
fn ask(path: &Path, target: &str) -> String {
    use std::io::{Read as _, Write as _};
    let mut stream = std::os::unix::net::UnixStream::connect(path).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    let request = format!("GET {target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

#[test]
fn a_metrics_socket_takes_the_management_socket_s_name() {
    assert_eq!(
        metrics_socket(Path::new("/run/agentrun/net/e/a/management.sock")),
        PathBuf::from("/run/agentrun/net/e/a/management.metrics")
    );
    assert_eq!(
        metrics_socket(Path::new("/run/agentrun/net/e/a/n")),
        PathBuf::from("/run/agentrun/net/e/a/n.metrics")
    );
}

#[test]
fn a_worker_refuses_settings_it_cannot_read() {
    let dir = short_dir("eb");
    let settings = dir.path().join("settings.json");
    std::fs::write(&settings, br#"{"max_executions": 0}"#).unwrap();
    let (_socket, manager) = notified(dir.path());
    let refused = run(
        &settings,
        id(),
        &dir.path().join("m.sock"),
        manager,
        CancellationToken::new(),
        RunMode::EMBEDDED,
    );
    assert!(refused.is_err());
}

/// A launcher that records the units it was asked to start and stop, and refuses to start one
/// while `refuse` is set.
#[derive(Debug, Default)]
struct Recorded {
    started: parking_lot::Mutex<Vec<WorkerUnit>>,
    stopped: parking_lot::Mutex<Vec<String>>,
    refuse: std::sync::atomic::AtomicBool,
    /// Whether the service manager says that no unit has a process.
    gone: std::sync::atomic::AtomicBool,
}

impl super::WorkerLauncher for std::sync::Arc<Recorded> {
    fn start(&self, unit: &WorkerUnit) -> crate::Result<()> {
        if self.refuse.load(std::sync::atomic::Ordering::Acquire) {
            return Err(crate::DaemonError::refused("the service manager refused"));
        }
        self.started.lock().push(unit.clone());
        Ok(())
    }

    fn stop(&self, unit: &str) -> crate::Result<()> {
        self.stopped.lock().push(unit.to_owned());
        Ok(())
    }

    fn is_gone(&self, _unit: &str) -> bool {
        self.gone.load(std::sync::atomic::Ordering::Acquire)
    }

    fn units(&self, _prefix: &str) -> Vec<String> {
        Vec::new()
    }
}

/// A node's configuration under `dir` with two spare groups, and its installed executable.
fn workers_under(dir: &Path) -> (NodeConfiguration, PathBuf) {
    let mut configuration = configuration();
    configuration.node.system_dir = dir.join("system");
    configuration.node.run_dir = dir.join("run");
    configuration.network.native.workers.spare_groups = 2;
    let deny = dir.join("deny.txt");
    std::fs::write(&deny, b"10.0.0.0/8\n").unwrap();
    configuration.network.deny_always_file = Some(deny);
    configuration.network.internal_allow_file = None;
    let source = dir.join("agentrund");
    std::fs::write(&source, b"the executable").unwrap();
    (configuration, source)
}

fn first_group(
    configuration: &NodeConfiguration,
    source: &Path,
    recorded: &std::sync::Arc<Recorded>,
) -> crate::Result<(agentrun_node::egress::EgressSupervisor, super::FirstGroup)> {
    first_group_in("boot-1", configuration, source, recorded)
}

fn first_group_in(
    boot: &str,
    configuration: &NodeConfiguration,
    source: &Path,
    recorded: &std::sync::Arc<Recorded>,
) -> crate::Result<(agentrun_node::egress::EgressSupervisor, super::FirstGroup)> {
    let launcher = super::UnitLauncher::new(configuration.clone(), std::sync::Arc::clone(recorded));
    let versions = Versions::new(configuration.clone(), source.to_path_buf());
    super::first_group(
        configuration,
        boot,
        &versions,
        std::sync::Arc::new(launcher),
    )
}

fn execution(generation: u64) -> agentrun_node::egress::ExecutionKey {
    agentrun_node::egress::ExecutionKey {
        epoch: 1,
        sandbox: agentrun_identity::SandboxId::parse(
            "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6",
        )
        .unwrap(),
        generation,
    }
}

#[test]
fn a_start_retains_the_executable_and_starts_one_group_as_a_transient_unit_before_it_is_ready() {
    let dir = tempfile::tempdir().unwrap();
    let (configuration, source) = workers_under(dir.path());
    let recorded = std::sync::Arc::new(Recorded::default());
    let (supervisor, first) = first_group(&configuration, &source, &recorded).unwrap();
    assert_eq!((first.taken, first.started), (0, true));
    assert!(first.retained <= first.took);
    let version = supervisor.active().unwrap();
    assert_eq!(
        recorded.started.lock().len(),
        1,
        "one group before the node is ready, not every spare"
    );
    assert!(
        supervisor.has_place(),
        "a networked create admitted at once finds a place"
    );
    assert_eq!(
        supervisor.prepare_all(),
        1,
        "the other spare group is prepared off the start's path"
    );
    assert!(supervisor.assign(execution(1)).is_ok());
    let started = recorded.started.lock().clone();
    assert_eq!(started.len(), 2);
    for unit in &started {
        let prefix = super::unit_prefix(&configuration.node.system_dir);
        assert_eq!(unit.unit, format!("{prefix}{}.service", unit.id));
        assert_eq!(unit.memory_max_mib, 128);
        assert!(
            unit.executable
                .ends_with(format!("objects/{}/agentrund", version.binary))
        );
        assert!(
            unit.settings
                .ends_with(format!("versions/{}/settings.json", version.version))
        );
        assert!(unit.executable.exists() && unit.settings.exists());
        // The unit's writable directory exists before the service manager sets it up.
        use std::os::unix::fs::PermissionsExt;
        let worker_dir = std::fs::metadata(&unit.worker_dir).unwrap();
        assert!(worker_dir.is_dir());
        assert_eq!(worker_dir.permissions().mode() & 0o777, 0o700);
    }
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&started[0].executable)
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o555);
}

#[test]
fn a_restart_starts_the_groups_whose_process_is_gone_again_before_it_is_ready() {
    let dir = tempfile::tempdir().unwrap();
    let (configuration, source) = workers_under(dir.path());
    let recorded = std::sync::Arc::new(Recorded::default());
    let (before, _) = first_group(&configuration, &source, &recorded).unwrap();
    assert_eq!(before.prepare_all(), 1);
    drop(before);
    let units = || {
        let started = recorded.started.lock();
        let mut units: Vec<_> = started.iter().map(|unit| unit.unit.clone()).collect();
        units.sort();
        units
    };
    let first_units = units();
    recorded.started.lock().clear();

    // Stopped by hand, say: nothing listens at their sockets, and their units have no process.
    recorded
        .gone
        .store(true, std::sync::atomic::Ordering::Release);
    let (again, first) = first_group(&configuration, &source, &recorded).unwrap();
    assert_eq!((first.taken, first.started), (2, false));
    assert_eq!((first.found.answered, first.found.started), (0, 2));
    assert_eq!(units(), first_units, "the same units");
    assert!(again.assign(execution(1)).is_ok());
}

#[test]
fn a_restart_whose_workers_may_live_and_do_not_answer_starts_another_group() {
    let dir = tempfile::tempdir().unwrap();
    let (configuration, source) = workers_under(dir.path());
    let recorded = std::sync::Arc::new(Recorded::default());
    drop(first_group(&configuration, &source, &recorded).unwrap());
    let silent = recorded.started.lock()[0].id;
    let (again, first) = first_group(&configuration, &source, &recorded).unwrap();
    assert_eq!((first.taken, first.found.silent), (1, 1));
    assert!(first.started && recorded.stopped.lock().is_empty());
    assert!(
        again
            .assign(execution(1))
            .is_ok_and(|group| group != silent)
    );
}

#[test]
fn a_reboot_of_the_host_starts_a_group_before_the_node_is_ready() {
    let dir = tempfile::tempdir().unwrap();
    let (configuration, source) = workers_under(dir.path());
    let recorded = std::sync::Arc::new(Recorded::default());
    drop(first_group(&configuration, &source, &recorded).unwrap());
    let (again, first) = first_group_in("boot-2", &configuration, &source, &recorded).unwrap();
    assert_eq!((first.taken, first.started), (0, true));
    let units: Vec<_> = recorded.started.lock().iter().map(|unit| unit.id).collect();
    assert_eq!(units.len(), 2);
    assert_eq!(again.assign(execution(1)), Ok(units[1]));
}

#[test]
fn a_client_of_the_service_manager_is_ended_at_its_time() {
    use std::time::{Duration, Instant};
    let words = |words: &[&str]| -> Vec<std::ffi::OsString> {
        words.iter().map(std::ffi::OsString::from).collect()
    };
    let began = Instant::now();
    let error = super::run_for(Duration::from_millis(50), "sleep", &words(&["20"])).unwrap_err();
    assert!(error.to_string().contains("did not end"), "{error}");
    assert!(began.elapsed() < Duration::from_secs(5));
    let wait = Duration::from_secs(10);
    let said = super::run_for(wait, "echo", &words(&["active"])).unwrap();
    assert_eq!(said, "active\n");
    super::run_for(wait, "false", &[]).unwrap_err();
    let gone = [
        "inactive",
        "failed",
        "active",
        "activating",
        "deactivating",
        "",
    ]
    .map(super::is_gone_state);
    assert_eq!(gone, [true, true, false, false, false, false]);
}

#[test]
fn a_refused_stop_of_a_unit_that_is_gone_is_done() {
    let stop = |stopped, gone: bool| super::gone_is_stopped(stopped, || gone);
    let refused = || {
        Err(crate::DaemonError::refused(
            "systemctl answered exit status: 5",
        ))
    };
    assert!(stop(Ok(String::new()), false).is_ok());
    assert!(stop(refused(), true).is_ok());
    assert!(stop(refused(), false).is_err());
}

#[tokio::test]
async fn a_management_socket_has_one_worker() {
    let dir = short_dir("l");
    let socket = dir.path().join("management.sock");
    let first = super::bind_management(&socket).unwrap();
    let error = super::bind_management(&socket).unwrap_err();
    assert!(
        error.to_string().contains("another worker holds"),
        "{error}"
    );
    std::os::unix::net::UnixStream::connect(&socket).unwrap();
    drop(first);
    // A program that another test starts at this moment holds the lock until it runs: it has every
    // open file until then.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while let Err(error) = super::bind_management(&socket) {
        assert!(std::time::Instant::now() < deadline, "{error}");
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

#[test]
fn a_start_whose_first_group_does_not_start_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (configuration, source) = workers_under(dir.path());
    let recorded = std::sync::Arc::new(Recorded::default());
    recorded
        .refuse
        .store(true, std::sync::atomic::Ordering::Release);
    assert!(first_group(&configuration, &source, &recorded).is_err());
    assert!(recorded.started.lock().is_empty());
    // The record of the group that did not start is gone: the next start takes nothing back.
    recorded
        .refuse
        .store(false, std::sync::atomic::Ordering::Release);
    let (supervisor, first) = first_group(&configuration, &source, &recorded).unwrap();
    assert_eq!((first.taken, first.started), (0, true));
    assert!(supervisor.assign(execution(1)).is_ok());
}

#[test]
fn a_start_with_no_executable_and_no_group_taken_back_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (configuration, source) = workers_under(dir.path());
    std::fs::remove_file(&source).unwrap();
    let recorded = std::sync::Arc::new(Recorded::default());
    assert!(first_group(&configuration, &source, &recorded).is_err());
    assert!(recorded.started.lock().is_empty());
}

#[test]
fn a_worker_whose_version_is_gone_is_an_orphan_its_unit_does_not_restart() {
    let dir = short_dir("o");
    let settings = dir.path().join("versions").join("v").join("settings.json");
    assert!(super::orphaned(&settings), "a missing settings file");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(&settings, b"{}").unwrap();
    assert!(!super::orphaned(&settings));
    assert!(super::FINAL_EXITS.contains(&super::ORPHANED_EXIT));
    let unit = unit_of(&configuration()).unwrap();
    assert!(
        unit.properties()
            .contains(&"RestartPreventExitStatus=78 203 226".to_owned())
    );
}
