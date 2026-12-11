#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::fd::OwnedFd;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_egress::{Binder, Bound, Denials, Worker, WorkerIdentity, WorkerSettings};
use agentrun_error::BoxError;
use agentrun_identity::{SandboxId, Uuid};
use agentrun_network_policy::CanonicalPolicy;
use agentrun_node::egress::{
    EgressSupervisor, ExecutionKey, SupervisorSettings, WorkerGroup, WorkerLauncher, WorkerVersion,
};
use agentrun_node::subsystems::{EgressAdmission, NetPlane, NetworkPlane, NoLink};
use agentrun_node_channel::net::v1 as wire;
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use super::{EgressFeeds, Key, management_socket};
use crate::native::{PolicySource, ResolvedPolicy};

const DIGEST: &str = "sha256:aa";

#[derive(Debug, Default)]
struct Launched;

impl WorkerLauncher for Launched {
    fn unit_of(&self, id: &Uuid) -> String {
        format!("agentrun-egress-{id}.service")
    }

    fn start(&self, _group: &WorkerGroup) -> Result<(), BoxError> {
        Ok(())
    }

    fn stop(&self, _unit: &str) -> Result<(), BoxError> {
        Ok(())
    }
}

/// Records each bind: whether a hub came with it and the admission's mark; and the worker's
/// export server, once an admission with a table is bound.
#[derive(Clone, Default)]
struct Binds(
    Arc<Mutex<Vec<(bool, u32)>>>,
    Arc<Mutex<Option<Arc<agentrun_egress::exports::ExportService>>>>,
);

impl Binder for Binds {
    fn bind(
        &self,
        hub: Option<OwnedFd>,
        _jail: Option<&wire::NamespaceIdentity>,
        admission: &Arc<agentrun_egress::Admission>,
    ) -> Result<Bound, String> {
        self.0.lock().push((hub.is_some(), admission.identity.mark));
        if let Some(service) = &admission.exports {
            *self.1.lock() = Some(Arc::clone(service));
        }
        Ok(Box::new(hub))
    }
}

struct OnePolicy;

impl PolicySource for OnePolicy {
    fn resolve(&self, digest: &str) -> Option<ResolvedPolicy> {
        if digest != DIGEST {
            return None;
        }
        let document = CanonicalPolicy::from_json(
            br#"{"allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": ["198.51.100.0/24"], "ports": [{"first": 443, "last": 443}]}]}, "deny": []}"#,
        )
        .unwrap();
        Some(ResolvedPolicy {
            effective: *document.digest(),
            restrictions: vec![Arc::new(document)],
            grants: None,
            inspected: true,
            dns: Vec::new(),
        })
    }
}

/// A worker serving group management connections at `socket` until its token is cancelled.
fn worker(socket: &Path, binds: Binds) -> (CancellationToken, std::thread::JoinHandle<()>) {
    std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
    let _ = std::fs::remove_file(socket);
    let listener = std::os::unix::net::UnixListener::bind(socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    let stop = CancellationToken::new();
    let stopped = stop.clone();
    let thread = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let listener = tokio::net::UnixListener::from_std(listener).unwrap();
            let mut worker = Worker::new(
                WorkerSettings::default(),
                WorkerIdentity {
                    id: vec![1; 16],
                    version: "ab".repeat(32),
                    pid: 1,
                    start_time: 1,
                    started_at: 1,
                },
                Arc::new(Denials::of_lists("", "").unwrap()),
                binds,
            );
            loop {
                let stream = tokio::select! {
                    () = stopped.cancelled() => return,
                    accepted = listener.accept() => accepted.unwrap().0,
                };
                tokio::select! {
                    () = stopped.cancelled() => return,
                    _ = agentrun_egress::channel::serve_management(stream, &mut worker, None, || 0) => {}
                }
            }
        });
    });
    (stop, thread)
}

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

fn admission(mark: u32) -> EgressAdmission {
    EgressAdmission {
        sandbox: sandbox(),
        epoch: 4,
        mark,
        generation: 2,
        admission: 1,
        policy_digest: DIGEST.to_owned(),
        forwards: Vec::new(),
        exports: None,
    }
}

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < until, "{what} within 10 s");
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct Setup {
    _dir: tempfile::TempDir,
    run_dir: std::path::PathBuf,
    supervisor: Arc<EgressSupervisor>,
    group: Uuid,
    plane: Arc<NetPlane>,
    feeds: Arc<EgressFeeds>,
    retired: Arc<Mutex<Vec<Key>>>,
}

fn setup() -> Setup {
    let dir = tempfile::Builder::new()
        .prefix("fd")
        .tempdir_in("/tmp")
        .unwrap();
    let run_dir = dir.path().join("run");
    let supervisor = Arc::new(EgressSupervisor::new(
        dir.path().join("workers"),
        SupervisorSettings {
            max_executions: 2,
            max_processes: 4,
            spare_groups: 1,
        },
        Arc::new(Launched),
    ));
    supervisor.offer_version(WorkerVersion {
        version: "ab".repeat(32),
        binary: "cd".repeat(32),
    });
    assert!(supervisor.prepare().unwrap());
    let group = supervisor.groups()[0].0;
    let plane = Arc::new(NetPlane::new(dir.path(), Arc::new(NoLink)));
    let retired = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&retired);
    let feeds = EgressFeeds::new(
        &run_dir,
        Arc::clone(&plane),
        Arc::new(|| Ok(OwnedFd::from(tempfile::tempfile().unwrap()))),
        Arc::new(OnePolicy),
        Arc::new(move |key| told.lock().push(key)),
    );
    plane.route_admissions(Arc::clone(&feeds) as _);
    feeds.attach(Arc::clone(&supervisor));
    Setup {
        _dir: dir,
        run_dir,
        supervisor,
        group,
        plane,
        feeds,
        retired,
    }
}

#[test]
fn an_admission_reaches_its_groups_worker_with_its_policy_and_the_hub_and_its_retirement_frees_its_place()
 {
    let setup = setup();
    let binds = Binds::default();
    let (stop, thread) = worker(
        &management_socket(&setup.run_dir, &setup.group),
        binds.clone(),
    );
    let execution = ExecutionKey {
        epoch: 4,
        sandbox: sandbox(),
        generation: 2,
    };
    // Placed before the gates open; nothing is connected yet.
    assert_eq!(
        setup.feeds.assign((4, 0x8000_0001), execution),
        Ok(setup.group)
    );
    // The admission dials its group's worker itself: no maintenance pass is waited for.
    setup.plane.admit(&admission(0x8000_0001)).unwrap();
    wait("the worker binds the admission", || {
        !binds.0.lock().is_empty()
    });
    assert_eq!(setup.feeds.maintain(), 0);
    assert_eq!(
        binds.0.lock()[0],
        (true, 0x8000_0001),
        "the hub came with the Admit"
    );
    // A later admission goes straight to the live feed.
    let second = ExecutionKey {
        epoch: 4,
        sandbox: SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v8-n9x8y7w6").unwrap(),
        generation: 1,
    };
    setup.feeds.assign((4, 0x8000_0002), second).unwrap();
    let mut other = admission(0x8000_0002);
    other.sandbox = second.sandbox;
    other.generation = 1;
    setup.plane.admit(&other).unwrap();
    wait("the second admission is bound", || {
        binds.0.lock().len() == 2
    });

    // The retirement: the worker confirms it, the place is free and the plane is told.
    setup.plane.retire(sandbox(), 4, 0x8000_0001).unwrap();
    wait("the retirement is confirmed", || {
        setup.retired.lock().contains(&(4, 0x8000_0001))
    });
    assert_eq!(setup.supervisor.executions_of(&setup.group), vec![second]);
    assert!(setup.plane.retiring().is_empty());
    stop.cancel();
    thread.join().unwrap();
}

#[test]
fn a_lost_feed_is_dialled_again_and_replays_its_admissions() {
    let setup = setup();
    let socket = management_socket(&setup.run_dir, &setup.group);
    let binds = Binds::default();
    let (stop, thread) = worker(&socket, binds.clone());
    setup
        .feeds
        .assign(
            (4, 0x8000_0001),
            ExecutionKey {
                epoch: 4,
                sandbox: sandbox(),
                generation: 2,
            },
        )
        .unwrap();
    setup.plane.admit(&admission(0x8000_0001)).unwrap();
    setup.feeds.maintain();
    wait("the first bind", || binds.0.lock().len() == 1);
    // The worker restarts: its connection ends, and the next pass dials the new one.
    stop.cancel();
    thread.join().unwrap();
    wait("the feed sees the loss", || {
        !setup.feeds.connected(&setup.group)
    });
    let restarted = Binds::default();
    let (stop, thread) = worker(&socket, restarted.clone());
    assert_eq!(setup.feeds.maintain(), 1);
    wait("the admission is replayed", || {
        restarted.0.lock().len() == 1
    });
    stop.cancel();
    thread.join().unwrap();
}

#[test]
fn a_retirement_no_group_holds_is_confirmed_at_once_and_an_unplaced_admission_is_placed() {
    let setup = setup();
    // No place was taken: the retirement is gone at once.
    setup.plane.retire(sandbox(), 4, 0x8000_0009).unwrap();
    assert!(setup.retired.lock().contains(&(4, 0x8000_0009)));
    // An admission restated with no place (a restart) is placed as it comes.
    setup.plane.admit(&admission(0x8000_0003)).unwrap();
    assert_eq!(setup.feeds.counts(), (1, 0));
    assert_eq!(setup.supervisor.executions_of(&setup.group).len(), 1);
}

#[test]
fn with_no_place_left_an_assignment_is_refused() {
    let setup = setup();
    for generation in 0..2 {
        let execution = ExecutionKey {
            epoch: 4,
            sandbox: sandbox(),
            generation,
        };
        setup
            .feeds
            .assign((4, 0x8000_0010 + generation as u32), execution)
            .unwrap();
    }
    let refused = setup
        .feeds
        .assign(
            (4, 0x8000_0020),
            ExecutionKey {
                epoch: 4,
                sandbox: sandbox(),
                generation: 9,
            },
        )
        .unwrap_err();
    assert!(refused.contains("no prepared"), "{refused}");
}

#[test]
fn a_transfer_waits_for_its_workers_acknowledgement_and_moves_the_execution_s_place() {
    let setup = setup();
    let binds = Binds::default();
    let (stop, thread) = worker(
        &management_socket(&setup.run_dir, &setup.group),
        binds.clone(),
    );
    let execution = ExecutionKey {
        epoch: 4,
        sandbox: sandbox(),
        generation: 2,
    };
    setup.feeds.assign((4, 0x8000_0001), execution).unwrap();
    // Before the feed is connected, a transfer fails at once.
    let identity = |mark: u32, admission: u64| wire::AdmissionIdentity {
        network_epoch: "e4".into(),
        sandbox_id: sandbox().to_string(),
        generation: 2,
        admission,
        mark,
        policy_digest: DIGEST.into(),
    };
    let (previous, next) = (identity(0x8000_0001, 1), identity(0x8000_0002, 2));
    let deadline = || Instant::now() + Duration::from_secs(5);
    let not_connected = setup.feeds.transfer(
        &previous,
        &next,
        wire::PolicyTransferPhase::Prepare,
        &[3; 16],
        deadline(),
    );
    assert!(not_connected.unwrap_err().contains("not connected"));
    // The admission dials its group's feed at once.
    setup.plane.admit(&admission(0x8000_0001)).unwrap();
    assert_eq!(setup.feeds.maintain(), 0);
    wait("the worker binds the admission", || {
        !binds.0.lock().is_empty()
    });
    // The worker acknowledges each phase of this operation and admission.
    for phase in [
        wire::PolicyTransferPhase::Prepare,
        wire::PolicyTransferPhase::Publish,
    ] {
        setup
            .feeds
            .transfer(&previous, &next, phase, &[3; 16], deadline())
            .unwrap();
    }
    setup.feeds.transferred((4, 0x8000_0001), (4, 0x8000_0002));
    // A refusal the worker answers is the transfer's failure: it serves no such admission.
    let unknown = identity(0x8000_0009, 9);
    let refused = setup.feeds.transfer(
        &unknown,
        &next,
        wire::PolicyTransferPhase::Prepare,
        &[4; 16],
        deadline(),
    );
    assert!(refused.unwrap_err().contains("not served"));
    // The replacement holds the execution's place: its retirement frees it.
    setup.plane.retire(sandbox(), 4, 0x8000_0002).unwrap();
    wait("the replacement's retirement is confirmed", || {
        setup.retired.lock().contains(&(4, 0x8000_0002))
    });
    assert!(setup.supervisor.executions_of(&setup.group).is_empty());
    // A transfer whose feed ends while it waits fails.
    stop.cancel();
    thread.join().unwrap();
    let ended = setup.feeds.transfer(
        &previous,
        &next,
        wire::PolicyTransferPhase::Prepare,
        &[5; 16],
        Instant::now() + Duration::from_millis(300),
    );
    assert!(ended.is_err());
}

#[test]
fn an_export_table_reaches_the_worker_after_its_images_and_an_addition_waits_for_its_answer() {
    use agentrun_node::subsystems::{ExportTableEntry, ExportTree};

    let setup = setup();
    let images = tempfile::tempdir().unwrap();
    let digest = |byte: u8| format!("sha256:{}", format!("{byte:02x}").repeat(32));
    for byte in [0x11u8, 0x22] {
        std::fs::write(
            images.path().join(format!("{byte:02x}").repeat(32)),
            vec![byte; 4096],
        )
        .unwrap();
    }
    setup.feeds.serve_images_from(images.path().to_path_buf());
    let binds = Binds::default();
    let (stop, thread) = worker(
        &management_socket(&setup.run_dir, &setup.group),
        binds.clone(),
    );
    let execution = ExecutionKey {
        epoch: 4,
        sandbox: sandbox(),
        generation: 2,
    };
    setup.feeds.assign((4, 0x8000_0001), execution).unwrap();
    let entry = |index: u32, tree: ExportTree, name: &str, byte: u8| ExportTableEntry {
        index,
        tree,
        name: name.to_owned(),
        digest: digest(byte),
        size_bytes: 4096,
        toolkit: format!("tk-{name}"),
    };
    let mut admitted = admission(0x8000_0001);
    admitted.exports = Some(vec![entry(0, ExportTree::Mounts, "0", 0x11)]);
    setup.plane.admit(&admitted).unwrap();
    assert_eq!(setup.feeds.maintain(), 0);
    wait("the worker serves the table", || binds.1.lock().is_some());
    let service = binds.1.lock().clone().unwrap();
    let key = agentrun_egress::AdmissionKey {
        epoch: "e4".to_owned(),
        mark: 0x8000_0001,
    };
    wait("the table holds the mount", || {
        service.read().table(&key).len() == 1
    });
    assert_eq!(
        service.read().images(),
        1,
        "the image came before its table"
    );

    // An addition waits for the worker's answer, its image handed over first.
    let deadline = Instant::now() + Duration::from_secs(10);
    setup.plane.add_exports(
        4,
        0x8000_0001,
        &[entry(1, ExportTree::Exports, "data", 0x22)],
    );
    let wired =
        agentrun_node::subsystems::export_entry(&entry(1, ExportTree::Exports, "data", 0x22))
            .unwrap();
    setup
        .feeds
        .add_exports((4, 0x8000_0001), vec![wired], deadline)
        .unwrap();
    assert_eq!(service.read().table(&key).len(), 2);
    // An image the node does not hold: the worker refuses the entry, and the call says so.
    let missing =
        agentrun_node::subsystems::export_entry(&entry(2, ExportTree::Exports, "gone", 0x33))
            .unwrap();
    let refused = setup
        .feeds
        .add_exports((4, 0x8000_0001), vec![missing], deadline)
        .unwrap_err();
    assert!(refused.contains("not held"), "{refused}");
    // A reconnect restates the table the plane holds: both entries.
    let admit = setup.plane.admit_of(4, 0x8000_0001).unwrap();
    assert_eq!(admit.exports.unwrap().entries.len(), 2);
    stop.cancel();
    thread.join().unwrap();
}

#[test]
fn an_admission_whose_worker_does_not_listen_yet_is_replayed_by_the_next_pass() {
    let setup = setup();
    setup
        .feeds
        .assign(
            (4, 0x8000_0001),
            ExecutionKey {
                epoch: 4,
                sandbox: sandbox(),
                generation: 2,
            },
        )
        .unwrap();
    // No worker listens: the admission's dial fails and is left to the next pass.
    setup.plane.admit(&admission(0x8000_0001)).unwrap();
    assert!(!setup.feeds.connected(&setup.group));
    let binds = Binds::default();
    let (stop, thread) = worker(
        &management_socket(&setup.run_dir, &setup.group),
        binds.clone(),
    );
    assert_eq!(setup.feeds.maintain(), 1);
    wait("the admission is replayed", || binds.0.lock().len() == 1);
    stop.cancel();
    thread.join().unwrap();
}
