#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_egress::{WorkerSettings, read_denials};
use agentrun_error::BoxError;
use agentrun_identity::Uuid;
use agentrun_network_policy::DenySet;
use agentrun_node::egress::{
    EgressSupervisor, SupervisorSettings, WAY_BACK, WorkerGroup, WorkerLauncher, WorkerVersion,
};
use agentrun_node_config::NodeConfiguration;

use super::{RETRY_AFTER, Versions, settings_of};
use crate::testkit::node_file;

/// A service manager whose every start and stop succeeds.
struct Starts;

impl WorkerLauncher for Starts {
    fn unit_of(&self, id: &Uuid) -> String {
        format!("{id}.service")
    }

    fn start(&self, _group: &WorkerGroup) -> Result<(), BoxError> {
        Ok(())
    }

    fn stop(&self, _unit: &str) -> Result<(), BoxError> {
        Ok(())
    }

    fn is_gone(&self, _unit: &str) -> bool {
        false
    }

    fn units(&self) -> Vec<String> {
        Vec::new()
    }
}

struct Setup {
    dir: tempfile::TempDir,
    configuration: NodeConfiguration,
    /// The installed executable.
    source: PathBuf,
    supervisor: EgressSupervisor,
}

/// A node with a deny list, an allow list and an installed executable.
fn setup() -> Setup {
    // A worker's socket has a path of at most 104 bytes on macOS, whose own directory is long.
    let dir = tempfile::Builder::new()
        .prefix("ar-versions-")
        .tempdir_in("/tmp")
        .unwrap();
    let mut configuration = NodeConfiguration::parse(&node_file(dir.path())).unwrap();
    configuration.node.system_dir = dir.path().join("system");
    let list = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, text).unwrap();
        Some(path)
    };
    configuration.network.deny_always_file = list("deny.txt", "203.0.113.0/24\n");
    configuration.network.internal_allow_file = list("allow.txt", "10.20.0.0/16\n");
    let source = dir.path().join("agentrund");
    std::fs::write(&source, "the executable").unwrap();
    let supervisor = EgressSupervisor::new(
        super::workers_dir(&configuration.node.system_dir),
        SupervisorSettings {
            max_executions: 2,
            max_processes: 4,
            spare_groups: 1,
        },
        "boot",
        Arc::new(Starts),
    );
    Setup {
        dir,
        configuration,
        source,
        supervisor,
    }
}

impl Setup {
    fn versions(&self) -> Versions {
        Versions::new(self.configuration.clone(), self.source.clone())
    }

    /// Brings the version offered last up until it is active; answers it.
    fn take_over(&self) -> WorkerVersion {
        self.supervisor.tend(Instant::now());
        self.supervisor.prepare_all();
        for (group, ..) in self.supervisor.groups() {
            self.supervisor.set_ready(&group, true);
        }
        self.supervisor.prepare_all();
        self.supervisor.active().unwrap()
    }

    /// The version the node offers as it starts.
    fn first(&self) -> (Versions, WorkerVersion) {
        let versions = self.versions();
        versions.offer(&self.supervisor).unwrap();
        (versions, self.take_over())
    }

    /// The addresses the workers of `version` refuse, as they read it.
    fn denials(&self, version: &WorkerVersion) -> DenySet {
        let path = settings_of(&self.configuration.node.system_dir, version);
        let settings = WorkerSettings::from_json(&std::fs::read(&path).unwrap()).unwrap();
        read_denials(&settings.in_dir(path.parent().unwrap())).unwrap()
    }

    /// The names under `kind` (`objects` or `versions`).
    fn kept(&self, kind: &str) -> BTreeSet<String> {
        let dir = super::workers_dir(&self.configuration.node.system_dir).join(kind);
        let entries = std::fs::read_dir(dir).unwrap();
        entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    /// Installs another executable, as an upgrade does.
    fn install(&self, text: &str) {
        let next = self.dir.path().join("next");
        std::fs::write(&next, text).unwrap();
        std::fs::rename(&next, &self.source).unwrap();
    }
}

fn denies(denials: &DenySet, address: &str) -> bool {
    denials.denies(address.parse().unwrap())
}

#[test]
fn a_worker_reads_the_lists_as_they_were_when_its_version_was_made() {
    let setup = setup();
    let (_, version) = setup.first();
    let judged = |version: &WorkerVersion| {
        let denials = setup.denials(version);
        ["203.0.113.9", "10.20.0.1", "10.21.0.1"].map(|address| denies(&denials, address))
    };
    assert_eq!(judged(&version), [true, false, true]);
    // An operator empties both: the workers of the version are none the wiser.
    std::fs::write(setup.dir.path().join("deny.txt"), "").unwrap();
    std::fs::write(setup.dir.path().join("allow.txt"), "").unwrap();
    assert_eq!(judged(&version), [true, false, true]);
    setup.versions().offer(&setup.supervisor).unwrap();
    let next = setup.take_over();
    assert_ne!(next.version, version.version);
    assert_eq!(next.binary, version.binary);
    assert_eq!(judged(&next), [false, true, true]);
}

#[test]
fn each_part_of_a_version_makes_another_one() {
    let setup = setup();
    let mut seen = BTreeSet::new();
    let mut offered = |setup: &Setup| {
        setup.versions().offer(&setup.supervisor).unwrap();
        assert!(seen.insert(setup.take_over().version));
    };
    offered(&setup);
    std::fs::write(setup.dir.path().join("allow.txt"), "10.30.0.0/16\n").unwrap();
    offered(&setup);
    std::fs::write(setup.dir.path().join("deny.txt"), "198.51.100.0/24\n").unwrap();
    offered(&setup);
    setup.install("another executable");
    offered(&setup);
    let mut setup = setup;
    setup.configuration.network.native.workers.memory_max_mib += 1;
    offered(&setup);
    setup.configuration.network.nat64 = vec!["2001:db8:64::/96".parse().unwrap()];
    offered(&setup);
}

#[test]
fn a_version_offered_again_is_the_same_and_whole() {
    let setup = setup();
    let (_, version) = setup.first();
    let workers = super::workers_dir(&setup.configuration.node.system_dir);
    let object = workers
        .join("objects")
        .join(&version.binary)
        .join("agentrund");
    let settings = settings_of(&setup.configuration.node.system_dir, &version);
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&object), mode(&settings)), (0o555, 0o444));
    let whole = std::fs::read(&settings).unwrap();
    // The host went down before all of it was on its disk.
    for path in [&object, &settings] {
        std::fs::remove_file(path).unwrap();
        std::fs::write(path, "th").unwrap();
    }
    setup.versions().offer(&setup.supervisor).unwrap();
    assert_eq!(setup.take_over(), version);
    assert_eq!(std::fs::read(&object).unwrap(), b"the executable");
    assert_eq!(std::fs::read(&settings).unwrap(), whole);
}

#[test]
fn a_list_no_worker_could_read_makes_no_version() {
    let setup = setup();
    let (_, version) = setup.first();
    std::fs::write(setup.dir.path().join("deny.txt"), "not a range\n").unwrap();
    let error = setup.versions().offer(&setup.supervisor).unwrap_err();
    assert!(error.to_string().contains("address denials"), "{error}");
    assert_eq!(setup.take_over(), version, "the active one serves on");
    assert_eq!(setup.kept("versions").len(), 1);
}

#[test]
fn a_replaced_executable_is_offered_once_it_stands_still() {
    let setup = setup();
    let (versions, first) = setup.first();
    let look = || versions.look(&setup.supervisor, Instant::now());
    look();
    look();
    assert_eq!(setup.kept("objects").len(), 1, "the same executable");
    // The list as it is by now is for the node's next start.
    std::fs::write(setup.dir.path().join("deny.txt"), "").unwrap();
    setup.install("half of an exec");
    look();
    setup.install("another executable");
    look();
    assert_eq!(setup.kept("objects").len(), 1, "it was still written");
    look();
    let next = setup.take_over();
    assert_ne!(next.binary, first.binary);
    assert!(denies(&setup.denials(&next), "203.0.113.9"));
    std::fs::remove_file(&setup.source).unwrap();
    look();
    assert_eq!(
        setup.take_over(),
        next,
        "one that is not there is waited for"
    );
}

#[test]
fn an_executable_that_cannot_be_kept_is_tried_again_after_a_while() {
    let setup = setup();
    let (versions, first) = setup.first();
    // A directory in its place opens and does not read.
    std::fs::remove_file(&setup.source).unwrap();
    std::fs::create_dir(&setup.source).unwrap();
    let began = Instant::now();
    let refused = |at: Duration| {
        versions.look(&setup.supervisor, began + at);
        versions.seen.lock().refused.map(|(_, since)| since - began)
    };
    let second = Duration::from_secs(1);
    assert_eq!(refused(Duration::ZERO), None);
    assert_eq!(refused(second), Some(second));
    assert_eq!(refused(second * 2), Some(second));
    assert_eq!(refused(second + RETRY_AFTER), Some(second + RETRY_AFTER));
    assert_eq!(setup.take_over(), first);
}

#[test]
fn what_no_group_runs_is_removed() {
    let setup = setup();
    let (versions, first) = setup.first();
    let execution = agentrun_node::egress::ExecutionKey {
        epoch: 1,
        sandbox: agentrun_identity::SandboxId::parse(
            "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6",
        )
        .unwrap(),
        generation: 1,
    };
    setup.supervisor.assign(execution).unwrap();
    let workers = super::workers_dir(&setup.configuration.node.system_dir);
    std::fs::create_dir(workers.join("versions").join(".retain-1")).unwrap();
    std::fs::write(workers.join("objects").join(".retain-1"), "half").unwrap();
    std::fs::create_dir(workers.join("objects").join("ef".repeat(32))).unwrap();
    std::fs::write(workers.join("objects").join("notes"), "an operator's").unwrap();
    let names = |names: &[&str]| {
        names
            .iter()
            .map(|&name| name.to_owned())
            .collect::<BTreeSet<_>>()
    };
    versions.tend(&setup.supervisor, Instant::now());
    assert_eq!(setup.kept("versions"), names(&[&first.version]));
    assert_eq!(setup.kept("objects"), names(&[&first.binary, "notes"]));

    setup.install("another executable");
    versions.look(&setup.supervisor, Instant::now());
    versions.look(&setup.supervisor, Instant::now());
    let next = setup.take_over();
    let late = Instant::now() + WAY_BACK;
    versions.tend(&setup.supervisor, late);
    assert_eq!(
        setup.kept("versions").len(),
        2,
        "an execution runs under it"
    );
    setup.supervisor.release(&execution);
    versions.tend(&setup.supervisor, late);
    assert_eq!(setup.kept("versions"), names(&[&next.version]));
    assert_eq!(setup.kept("objects"), names(&[&next.binary, "notes"]));
}
