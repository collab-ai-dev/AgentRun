#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::fd::OwnedFd;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_egress::{
    Binder, Binds as Binding, Bound, DOCUMENTS_IN_WAIT, Worker, WorkerIdentity, WorkerSettings,
};
use agentrun_error::BoxError;
use agentrun_identity::{SandboxId, Uuid};
use agentrun_network_policy::{CanonicalPolicy, DenySet};
use agentrun_node::egress::{
    EgressSupervisor, ExecutionKey, SILENT_FOR, SupervisorSettings, WAY_BACK, WorkerGroup,
    WorkerLauncher, WorkerVersion,
};
use agentrun_node::subsystems::{EgressAdmission, NetPlane, NetworkPlane, NoLink};
use agentrun_node_channel::net::v1 as wire;
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use super::{EgressFeeds, HubDescriptor, Key, management_socket};
use crate::native::{PolicySource, ResolvedPolicy};

const DIGEST: &str = "sha256:aa";

/// Counts the units stopped, and refuses to start one while `refuse` is set.
#[derive(Debug, Default)]
struct Launched {
    stops: AtomicUsize,
    refuse: AtomicBool,
}

impl WorkerLauncher for Launched {
    fn unit_of(&self, id: &Uuid) -> String {
        format!("agentrun-egress-{id}.service")
    }

    fn start(&self, _group: &WorkerGroup) -> Result<(), BoxError> {
        if self.refuse.load(Ordering::SeqCst) {
            return Err(BoxError::new(crate::DaemonError::refused("no unit starts")));
        }
        Ok(())
    }

    fn stop(&self, _unit: &str) -> Result<(), BoxError> {
        self.stops.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn is_gone(&self, _unit: &str) -> bool {
        false
    }

    fn units(&self) -> Vec<String> {
        Vec::new()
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
    ) -> Binding {
        self.0.lock().push((hub.is_some(), admission.mark()));
        if let Some(service) = &admission.servers().exports {
            *self.1.lock() = Some(Arc::clone(service));
        }
        bound(hub)
    }
}

/// A bind that is done, and keeps `held`.
fn bound(held: impl Send + 'static) -> Binding {
    Box::pin(std::future::ready(Ok(Box::new(held) as Bound)))
}

struct OnePolicy;

impl PolicySource for OnePolicy {
    fn resolve(&self, digest: &str) -> Option<ResolvedPolicy> {
        // One of many of their own, each of a document it shares and one that is its own.
        if let Some(number) = digest.strip_prefix("numbered-") {
            let document = |name: &str| {
                let json = format!(
                    r#"{{"allow": {{"mode": "rules", "rules": [{{"transport": "tcp", "domains": ["{name}.test"]}}]}}, "deny": []}}"#
                );
                Arc::new(CanonicalPolicy::from_json(json.as_bytes()).unwrap())
            };
            let restrictions = vec![document("shared"), document(number)];
            return Some(ResolvedPolicy {
                effective: *restrictions[1].digest(),
                restrictions,
                grants: None,
                inspected: false,
                dns: Vec::new(),
            });
        }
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
    worker_as(socket, binds, vec![1; 16])
}

/// The worker of the group `id` names, binding with `binder`.
fn worker_as<B: Binder + 'static>(
    socket: &Path,
    binds: B,
    id: Vec<u8>,
) -> (CancellationToken, std::thread::JoinHandle<()>) {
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
                    id,
                    version: "ab".repeat(32),
                    pid: i32::try_from(std::process::id()).unwrap(),
                    start_time: 1,
                    started_at: 1,
                },
                Arc::new(DenySet::of_lists("", "", &[]).unwrap()),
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
        flows: None,
        group: None,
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
    launched: Arc<Launched>,
    supervisor: Arc<EgressSupervisor>,
    group: Uuid,
    plane: Arc<NetPlane>,
    feeds: Arc<EgressFeeds>,
    retired: Arc<Mutex<Vec<Key>>>,
}

fn setup() -> Setup {
    setup_with(Arc::new(|| {
        Ok(OwnedFd::from(tempfile::tempfile().unwrap()))
    }))
}

/// A set-up whose feeds take the hub's descriptor from `hub`.
fn setup_with(hub: HubDescriptor) -> Setup {
    let dir = tempfile::Builder::new()
        .prefix("fd")
        .tempdir_in("/tmp")
        .unwrap();
    let run_dir = dir.path().join("run");
    let launched = Arc::new(Launched::default());
    let supervisor = Arc::new(EgressSupervisor::new(
        dir.path().join("workers"),
        SupervisorSettings {
            max_executions: 2,
            max_processes: 4,
            spare_groups: 1,
        },
        "boot",
        Arc::clone(&launched) as _,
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
        hub,
        Arc::new(OnePolicy),
        Arc::new(move |key| told.lock().push(key)),
    );
    plane.route_admissions(Arc::clone(&feeds) as _);
    feeds.attach(Arc::clone(&supervisor));
    // The start of a node that holds nothing: its recovery is over at once.
    feeds.settle();
    Setup {
        _dir: dir,
        run_dir,
        launched,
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
fn a_guest_s_traffic_is_counted_from_the_counters_its_admit_carried() {
    let setup = setup();
    let binds = Binds::default();
    let (stop, thread) = worker(
        &management_socket(&setup.run_dir, &setup.group),
        binds.clone(),
    );
    // The TAP's counters as the host reads them: the guest sends what the TAP receives.
    let counters = Arc::new(Mutex::new(Some(wire::LinkCounters {
        rx_bytes: 1_000,
        rx_packets: 10,
        tx_bytes: 2_000,
        tx_packets: 20,
    })));
    let (read, asked) = (Arc::clone(&counters), Arc::new(Mutex::new(Vec::new())));
    let names = Arc::clone(&asked);
    setup.feeds.count_with(Arc::new(move |tap: &str| {
        names.lock().push(tap.to_owned());
        *read.lock()
    }));
    setup.plane.set_slot(
        sandbox(),
        agentrun_node::subsystems::SlotFacts {
            jail: wire::NamespaceIdentity {
                device: 1,
                inode: 2,
            },
            interface: "tap-one".to_owned(),
            listeners: Vec::new(),
            gateway: "169.254.0.1".parse().unwrap(),
        },
    );
    let key = (4, 0x8000_0001);
    let soon = || Instant::now() + Duration::from_secs(5);
    assert!(
        setup.feeds.usage(key, soon()).is_none(),
        "nothing serves it"
    );
    setup.plane.admit(&admission(key.1)).unwrap();
    wait("the worker binds the admission", || {
        !binds.0.lock().is_empty()
    });
    *counters.lock() = Some(wire::LinkCounters {
        rx_bytes: 1_300,
        rx_packets: 13,
        tx_bytes: 7_000,
        tx_packets: 24,
    });
    let traffic = setup.feeds.usage(key, soon()).unwrap();
    assert_eq!(
        (traffic.from_guest_bytes, traffic.from_guest_packets),
        (300, 3)
    );
    assert_eq!(
        (traffic.to_guest_bytes, traffic.to_guest_packets),
        (5_000, 4)
    );
    // The worker states the time by its own clock, which stands at zero here.
    assert_eq!(traffic.since_ms, 0);
    assert!(asked.lock().iter().all(|tap| tap == "tap-one"));

    // Counters that cannot be read count nothing, and an ended feed answers nothing.
    *counters.lock() = None;
    assert!(setup.feeds.usage(key, soon()).is_none());
    *counters.lock() = Some(wire::LinkCounters::default());
    stop.cancel();
    thread.join().unwrap();
    wait("the feed sees the loss", || {
        !setup.feeds.connected(&setup.group)
    });
    assert!(setup.feeds.usage(key, soon()).is_none());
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

/// A worker that takes `takes` between an admission and its listeners, or refuses it.
#[derive(Clone)]
struct Slow {
    takes: Duration,
    refuses: Option<&'static str>,
    bound: Arc<std::sync::atomic::AtomicUsize>,
}

impl Slow {
    fn new(takes: Duration, refuses: Option<&'static str>) -> Slow {
        Slow {
            takes,
            refuses,
            bound: Arc::default(),
        }
    }

    fn bound(&self) -> usize {
        self.bound.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl Binder for Slow {
    fn bind(
        &self,
        hub: Option<OwnedFd>,
        _jail: Option<&wire::NamespaceIdentity>,
        _admission: &Arc<agentrun_egress::Admission>,
    ) -> Binding {
        let slow = self.clone();
        Box::pin(async move {
            tokio::time::sleep(slow.takes).await;
            if let Some(reason) = slow.refuses {
                return Err(reason.to_owned());
            }
            slow.bound.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(Box::new(hub) as Bound)
        })
    }
}

const SERVED: Key = (4, 0x8000_0001);

/// States the one admission of `setup`, placed in its group.
fn state_admission(setup: &Setup) {
    let execution = ExecutionKey {
        epoch: 4,
        sandbox: sandbox(),
        generation: 2,
    };
    setup.feeds.assign(SERVED, execution).unwrap();
    setup.plane.admit(&admission(SERVED.1)).unwrap();
}

#[test]
fn a_start_waits_until_its_worker_bound_its_listeners() {
    let setup = setup();
    let slow = Slow::new(Duration::from_millis(400), None);
    let (stop, thread) = worker_as(
        &management_socket(&setup.run_dir, &setup.group),
        slow.clone(),
        vec![1; 16],
    );
    // An admission no group holds is refused at once.
    let far = || Instant::now() + Duration::from_secs(10);
    assert!(setup.feeds.await_served(SERVED, far()).is_err());
    state_admission(&setup);
    // A deadline that comes first ends the wait.
    let soon = Instant::now() + Duration::from_millis(20);
    let error = setup.feeds.await_served(SERVED, soon).unwrap_err();
    assert!(error.contains("in time"), "{error}");
    setup.feeds.await_served(SERVED, far()).unwrap();
    assert_eq!(slow.bound(), 1, "its listeners were bound by then");
    // The answer is kept: a wait that comes later finds it.
    setup.feeds.await_served(SERVED, Instant::now()).unwrap();
    // A retired admission is served no more.
    setup.plane.retire(sandbox(), SERVED.0, SERVED.1).unwrap();
    assert!(setup.feeds.await_served(SERVED, far()).is_err());
    stop.cancel();
    thread.join().unwrap();
}

#[test]
fn a_worker_s_refusal_ends_the_wait_with_its_reason() {
    let setup = setup();
    let slow = Slow::new(Duration::ZERO, Some("the port is taken"));
    let (stop, thread) = worker_as(
        &management_socket(&setup.run_dir, &setup.group),
        slow,
        vec![1; 16],
    );
    state_admission(&setup);
    let asked = Instant::now();
    let error = setup
        .feeds
        .await_served(SERVED, asked + Duration::from_secs(10))
        .unwrap_err();
    assert!(error.contains("the port is taken"), "{error}");
    assert!(asked.elapsed() < Duration::from_secs(5));
    stop.cancel();
    thread.join().unwrap();
}

/// The worker ends before it answers: the wait goes on over the next connection, which is stated
/// the admission again.
#[test]
fn a_wait_goes_on_over_a_worker_that_starts_again() {
    let setup = setup();
    let socket = management_socket(&setup.run_dir, &setup.group);
    std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
    // A worker that takes the connection and never answers.
    let silent = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    state_admission(&setup);
    let (held, _) = silent.accept().unwrap();
    let feeds = Arc::clone(&setup.feeds);
    let waiting = std::thread::spawn(move || {
        feeds.await_served(SERVED, Instant::now() + Duration::from_secs(20))
    });
    drop((held, silent));
    wait("the feed sees the loss", || {
        !setup.feeds.connected(&setup.group)
    });
    let slow = Slow::new(Duration::ZERO, None);
    let (stop, thread) = worker_as(&socket, slow.clone(), vec![1; 16]);
    assert_eq!(setup.feeds.maintain(), 1);
    waiting.join().unwrap().unwrap();
    assert_eq!(slow.bound(), 1);
    stop.cancel();
    thread.join().unwrap();
    // What a worker that is gone said holds no longer.
    wait("the feed sees the second loss", || {
        !setup.feeds.connected(&setup.group)
    });
    wait("its answer is forgotten", || {
        setup.feeds.await_served(SERVED, Instant::now()).is_err()
    });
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
fn a_retirement_asked_for_twice_waits_for_its_worker_still() {
    let setup = setup();
    setup.plane.admit(&admission(0x8000_0001)).unwrap();
    for _ in 0..2 {
        setup.plane.retire(sandbox(), 4, 0x8000_0001).unwrap();
        assert!(setup.retired.lock().is_empty());
        assert_eq!(setup.supervisor.executions_of(&setup.group).len(), 1);
    }
    let (stop, thread) = worker(
        &management_socket(&setup.run_dir, &setup.group),
        Binds::default(),
    );
    wait("its worker confirms it", || {
        setup.feeds.maintain();
        setup.retired.lock().contains(&(4, 0x8000_0001))
    });
    assert!(setup.supervisor.executions_of(&setup.group).is_empty());
    stop.cancel();
    thread.join().unwrap();
}

/// The execution of [`admission`].
fn execution() -> ExecutionKey {
    ExecutionKey {
        epoch: 4,
        sandbox: sandbox(),
        generation: 2,
    }
}

/// Another version than [`setup`]'s takes over, for good.
fn another_version_takes_over(supervisor: &EgressSupervisor) {
    let version = WorkerVersion {
        version: "ef".repeat(32),
        binary: "cd".repeat(32),
    };
    supervisor.offer_version(version.clone());
    assert!(supervisor.prepare_all() > 0);
    for (group, ..) in supervisor.groups() {
        supervisor.set_ready(&group, true);
    }
    supervisor.prepare_all();
    assert_eq!(supervisor.active(), Some(version));
    // The time in which the old one could be taken back is over.
    supervisor.tend(Instant::now() + WAY_BACK);
}

/// The execution of another sandbox, by the last digit of its identity.
fn another(digit: u8) -> ExecutionKey {
    let text = format!("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v{digit}-n9x8y7w6");
    ExecutionKey {
        sandbox: SandboxId::parse(&text).unwrap(),
        ..execution()
    }
}

/// The admission `mark` of `execution`.
fn admission_of(execution: ExecutionKey, mark: u32) -> EgressAdmission {
    EgressAdmission {
        sandbox: execution.sandbox,
        generation: execution.generation,
        ..admission(mark)
    }
}

#[test]
fn a_group_is_ready_while_its_worker_is_heard() {
    let setup = setup();
    let socket = management_socket(&setup.run_dir, &setup.group);
    let ready = || setup.supervisor.census().ready == 1;
    let (stop, thread) = worker(&socket, Binds::default());
    setup.plane.admit(&admission(SERVED.1)).unwrap();
    assert!(setup.feeds.connected(&setup.group) && ready());
    stop.cancel();
    thread.join().unwrap();
    wait("the group is not ready", || !ready());
    // It takes nothing new, and keeps what it has.
    let refused = setup.feeds.assign((4, 0x8000_0002), another(8));
    assert!(refused.unwrap_err().contains("no ready egress worker"));
    assert_eq!(
        setup.feeds.assign((4, 0x8000_0003), execution()),
        Ok(setup.group)
    );
    assert_eq!(setup.feeds.maintain(), 0);
    let (stop, thread) = worker(&socket, Binds::default());
    assert_eq!(setup.feeds.maintain(), 1);
    wait("the group is ready again", ready);
    assert!(setup.feeds.assign((4, 0x8000_0002), another(8)).is_ok());
    stop.cancel();
    thread.join().unwrap();
}

/// A process that hangs keeps its connection open and answers nothing.
#[test]
fn a_connection_that_says_nothing_is_ended_and_one_that_beats_is_not() {
    let setup = setup();
    let hanging = management_socket(&setup.run_dir, &setup.group);
    std::fs::create_dir_all(hanging.parent().unwrap()).unwrap();
    let listener = std::os::unix::net::UnixListener::bind(&hanging).unwrap();
    setup.feeds.assign((4, 0x8000_0001), another(8)).unwrap();
    setup.feeds.assign((4, 0x8000_0002), another(9)).unwrap();
    assert!(setup.supervisor.prepare().unwrap());
    let groups = setup.supervisor.groups();
    let beating = groups.iter().find(|(id, ..)| *id != setup.group).unwrap().0;
    let (stop, thread) = worker(
        &management_socket(&setup.run_dir, &beating),
        Binds::default(),
    );
    assert_eq!(setup.feeds.maintain(), 2);
    let connection = |group: &Uuid| {
        let state = setup.feeds.state.lock();
        state.feeds[group].live().map(|connection| connection.id)
    };
    let first = connection(&beating);
    assert!(first.is_some() && connection(&setup.group).is_some());
    let began = Instant::now();
    wait("the silent connection ends", || {
        connection(&setup.group).is_none()
    });
    assert!(began.elapsed() >= super::SILENT_AFTER - Duration::from_millis(500));
    wait("its group is not ready", || {
        setup.supervisor.census().silent == 1
    });
    assert_eq!(connection(&beating), first);
    drop(listener);
    stop.cancel();
    thread.join().unwrap();
}

/// Refuses the first binds, as many as it holds.
#[derive(Clone, Default)]
struct RefusesFirst(Arc<AtomicUsize>, Binds);

impl Binder for RefusesFirst {
    fn bind(
        &self,
        hub: Option<OwnedFd>,
        jail: Option<&wire::NamespaceIdentity>,
        admission: &Arc<agentrun_egress::Admission>,
    ) -> Binding {
        let left = self
            .0
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            });
        if left.is_ok() {
            let refused = Err("the address is taken".to_owned());
            return Box::pin(std::future::ready(refused));
        }
        self.1.bind(hub, jail, admission)
    }
}

/// A worker keeps a policy no longer than its last user, and the documents of a connection only
/// until they are forgotten: each update brings what its policy needs, and the first one's policy
/// is there again when it is asked for.
#[test]
fn each_of_many_updates_brings_the_policy_it_needs() {
    let setup = setup();
    let (stop, thread) = worker(
        &management_socket(&setup.run_dir, &setup.group),
        Binds::default(),
    );
    state_admission(&setup);
    let within = || Instant::now() + Duration::from_secs(5);
    setup.feeds.await_served(SERVED, within()).unwrap();
    let mut previous = wire::AdmissionIdentity {
        network_epoch: format!("e{}", SERVED.0),
        sandbox_id: sandbox().to_string(),
        generation: 2,
        admission: 1,
        mark: SERVED.1,
        policy_digest: DIGEST.into(),
    };
    let mut windows = 1;
    let mut sent = 1;
    let numbers = (0..2 * DOCUMENTS_IN_WAIT).chain([0, 1]);
    for (number, step) in numbers.zip(1..) {
        let next = wire::AdmissionIdentity {
            admission: previous.admission + 1,
            mark: SERVED.1 + step,
            policy_digest: format!("numbered-{number}"),
            ..previous.clone()
        };
        for phase in [
            wire::PolicyTransferPhase::Prepare,
            wire::PolicyTransferPhase::Publish,
        ] {
            setup
                .feeds
                .transfer(&previous, &next, phase, &[3; 16], within())
                .unwrap();
        }
        let key = |identity: &wire::AdmissionIdentity| (SERVED.0, identity.mark);
        setup.feeds.transferred(key(&previous), key(&next));
        previous = next;
        let held = setup.feeds.state.lock().feeds[&setup.group].documents.len();
        assert!(held <= DOCUMENTS_IN_WAIT);
        windows += usize::from(held < sent);
        sent = held;
    }
    assert_eq!(windows, 3);
    // One that is refused may lack a document the worker let go: the next brings all of them.
    let unknown = wire::AdmissionIdentity {
        mark: 9,
        ..previous.clone()
    };
    let prepare = wire::PolicyTransferPhase::Prepare;
    setup
        .feeds
        .transfer(&previous, &unknown, prepare, &[4; 16], within())
        .unwrap_err();
    assert!(
        setup.feeds.state.lock().feeds[&setup.group]
            .documents
            .is_empty()
    );
    stop.cancel();
    thread.join().unwrap();
}

#[test]
fn a_refused_admission_is_offered_again_until_it_is_served() {
    let setup = setup();
    let binder = RefusesFirst(Arc::new(AtomicUsize::new(2)), Binds::default());
    let (stop, thread) = worker_as(
        &management_socket(&setup.run_dir, &setup.group),
        binder.clone(),
        vec![1; 16],
    );
    let unserved = || setup.feeds.state.lock().unserved.len();
    let answer = || {
        let until = Instant::now() + Duration::from_secs(5);
        setup.feeds.await_served(SERVED, until)
    };
    state_admission(&setup);
    assert_eq!(answer(), Err("the address is taken".to_owned()));
    assert_eq!(unserved(), 1);
    // Not before its time; then again, twice as long after each refusal.
    let now = Instant::now();
    setup.feeds.offer_again(now);
    assert_eq!(binder.0.load(Ordering::SeqCst), 1);
    setup.feeds.offer_again(now + Duration::from_millis(1_100));
    assert_eq!(answer(), Err("the address is taken".to_owned()));
    setup.feeds.offer_again(now + Duration::from_millis(2_200));
    assert_eq!(binder.0.load(Ordering::SeqCst), 0);
    assert_eq!(unserved(), 1);
    setup.feeds.offer_again(now + Duration::from_millis(3_300));
    assert_eq!(answer(), Ok(()));
    assert_eq!((unserved(), binder.1.0.lock().len()), (0, 1));
    stop.cancel();
    thread.join().unwrap();
}

#[test]
fn an_admission_with_no_place_is_offered_again_once_a_group_has_one() {
    let setup = setup();
    for (mark, execution) in [(0x8000_0002, another(8)), (0x8000_0003, another(9))] {
        setup.feeds.assign((4, mark), execution).unwrap();
    }
    setup.plane.admit(&admission(SERVED.1)).unwrap();
    let placed = || setup.supervisor.group_of(&execution());
    assert_eq!(placed(), None);
    assert!(setup.supervisor.prepare().unwrap());
    setup
        .feeds
        .offer_again(Instant::now() + Duration::from_secs(2));
    assert!(placed().is_some_and(|group| group != setup.group));
    // One that ends meanwhile is offered no more.
    setup
        .plane
        .admit(&admission_of(another(7), 0x8000_0004))
        .unwrap();
    setup.feeds.state.lock().not_served((4, 0x8000_0004));
    setup
        .plane
        .retire(another(7).sandbox, 4, 0x8000_0004)
        .unwrap();
    assert!(
        !setup
            .feeds
            .state
            .lock()
            .unserved
            .contains_key(&(4, 0x8000_0004))
    );
}

/// Opening the hub or an image may take long: the feeds are free meanwhile, and so are the
/// creates of the other groups.
#[test]
fn an_admission_waits_for_no_descriptor() {
    let gate = Arc::new(Mutex::new(()));
    let opening = Arc::clone(&gate);
    let setup = setup_with(Arc::new(move || {
        drop(opening.lock());
        Ok(OwnedFd::from(tempfile::tempfile().unwrap()))
    }));
    let binds = Binds::default();
    let (stop, thread) = worker(
        &management_socket(&setup.run_dir, &setup.group),
        binds.clone(),
    );
    let closed = gate.lock();
    state_admission(&setup);
    let second = (4, 0x8000_0002);
    setup.feeds.assign(second, another(8)).unwrap();
    setup
        .plane
        .admit(&admission_of(another(8), second.1))
        .unwrap();
    assert_eq!(setup.feeds.counts(), (2, 0));
    assert!(binds.0.lock().is_empty());
    drop(closed);
    let until = Instant::now() + Duration::from_secs(5);
    for key in [SERVED, second] {
        assert_eq!(setup.feeds.await_served(key, until), Ok(()));
    }
    let bound = binds.0.lock().clone();
    assert_eq!(bound.len(), 2);
    assert!(bound.iter().all(|(hub, _)| *hub), "each came with the hub");
    stop.cancel();
    thread.join().unwrap();
}

#[test]
fn an_admission_whose_hub_does_not_open_is_offered_again() {
    let refused = Arc::new(AtomicUsize::new(1));
    let left = Arc::clone(&refused);
    let setup = setup_with(Arc::new(move || {
        let refuses = left.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
            left.checked_sub(1)
        });
        match refuses {
            Ok(_) => Err(BoxError::new(crate::DaemonError::refused("no hub"))),
            Err(_) => Ok(OwnedFd::from(tempfile::tempfile().unwrap())),
        }
    }));
    let binds = Binds::default();
    let (stop, thread) = worker(
        &management_socket(&setup.run_dir, &setup.group),
        binds.clone(),
    );
    state_admission(&setup);
    wait("it waits to be offered again", || {
        setup.feeds.state.lock().unserved.contains_key(&SERVED)
    });
    assert!(binds.0.lock().is_empty());
    setup
        .feeds
        .offer_again(Instant::now() + Duration::from_secs(2));
    let until = Instant::now() + Duration::from_secs(5);
    assert_eq!(setup.feeds.await_served(SERVED, until), Ok(()));
    assert!(setup.feeds.state.lock().unserved.is_empty());
    stop.cancel();
    thread.join().unwrap();
}

/// A process that hangs reads nothing: what waits for it is bounded, and nothing is lost, since
/// the next connection states what holds.
#[test]
fn a_feed_with_no_room_for_more_ends() {
    let setup = setup();
    let hanging = management_socket(&setup.run_dir, &setup.group);
    std::fs::create_dir_all(hanging.parent().unwrap()).unwrap();
    let listener = std::os::unix::net::UnixListener::bind(&hanging).unwrap();
    assert_eq!(setup.feeds.maintain(), 1);
    let send = |frames: usize| {
        let frames = (0..frames).map(|_| super::Frame::Encoded(vec![0; 1 << 10]));
        let state = setup.feeds.state.lock();
        EgressFeeds::queue(&state.feeds[&setup.group], frames.collect());
    };
    send(super::MOST_QUEUED / 2);
    assert!(setup.feeds.connected(&setup.group));
    let began = Instant::now();
    // Far more than the socket and the queue take together: the next one finds no room.
    send(super::MOST_QUEUED * 2);
    send(1);
    assert!(!setup.feeds.connected(&setup.group));
    assert!(began.elapsed() < super::SILENT_AFTER);
    drop(listener);
    let (stop, thread) = worker(&hanging, Binds::default());
    wait("its feed is there again", || setup.feeds.maintain() == 1);
    wait("its worker is heard", || {
        setup.supervisor.census().silent == 0
    });
    state_admission(&setup);
    let until = Instant::now() + Duration::from_secs(5);
    assert_eq!(setup.feeds.await_served(SERVED, until), Ok(()));
    stop.cancel();
    thread.join().unwrap();
}

/// The process of a group is gone and starts no more: nothing holds what it served.
#[test]
fn what_a_group_that_went_served_goes_to_another() {
    let setup = setup();
    assert_eq!(
        setup.feeds.assign(SERVED, execution()),
        Ok(setup.group),
        "its place"
    );
    // Both places are taken before an admission finds that no worker listens.
    setup.feeds.assign((4, 0x8000_0002), another(8)).unwrap();
    setup.plane.admit(&admission(SERVED.1)).unwrap();
    setup
        .plane
        .admit(&admission_of(another(8), 0x8000_0002))
        .unwrap();
    setup
        .plane
        .retire(another(8).sandbox, 4, 0x8000_0002)
        .unwrap();
    assert!(setup.retired.lock().is_empty());
    // No worker ever listened: the group is silent, and another is prepared.
    assert_eq!(setup.supervisor.census().silent, 1);
    assert!(setup.supervisor.prepare().unwrap());
    setup.launched.refuse.store(true, Ordering::SeqCst);
    setup.supervisor.tend(Instant::now() + SILENT_FOR);
    setup.feeds.maintain();
    let group = setup.supervisor.group_of(&execution());
    assert!(group.is_some_and(|group| group != setup.group));
    assert_eq!(*setup.retired.lock(), vec![(4, 0x8000_0002)]);
    assert_eq!(setup.feeds.counts(), (1, 0));
}

/// A worker that does not say what it serves as its node starts again is stated nothing before
/// recovery restated it all: a state that names less would end the flows of the rest.
#[test]
fn a_worker_heard_late_loses_nothing_it_serves() {
    let dir = tempfile::Builder::new()
        .prefix("fd")
        .tempdir_in("/tmp")
        .unwrap();
    let first = process(dir.path(), false);
    first.feeds.attach(Arc::clone(&first.supervisor));
    first.feeds.settle();
    let binder = Tracked::default();
    let group = first
        .feeds
        .assign(SERVED, execution())
        .expect("a place for the first");
    let (stop, thread) = worker_as(
        &management_socket(&dir.path().join("run"), &group),
        binder.clone(),
        group.as_bytes().to_vec(),
    );
    let of = |execution: ExecutionKey, mark: u32| {
        let mut admission = admission_of(execution, mark);
        admission.group = Some(group);
        admission
    };
    let second = (4, 0x8000_0002);
    first.feeds.assign(second, another(8)).unwrap();
    first.plane.admit(&of(execution(), SERVED.1)).unwrap();
    first.plane.admit(&of(another(8), second.1)).unwrap();
    wait("both are bound", || binder.bound.lock().len() == 2);
    first.plane.route_admissions(Arc::new(NoLink));
    drop(first);

    let again = process_that(dir.path(), |supervisor| {
        supervisor.recover();
        assert_eq!(supervisor.verify(&|_| false).silent, 2);
    });
    again.feeds.attach(Arc::clone(&again.supervisor));
    again.plane.admit(&of(execution(), SERVED.1)).unwrap();
    again.feeds.maintain();
    assert!(!again.feeds.connected(&group), "the second is not restated");
    again.plane.admit(&of(another(8), second.1)).unwrap();
    again.feeds.settle();
    again.feeds.maintain();
    let until = Instant::now() + Duration::from_secs(5);
    for key in [SERVED, second] {
        assert_eq!(again.feeds.await_served(key, until), Ok(()));
    }
    assert!(binder.closed.lock().is_empty());
    assert_eq!(binder.bound.lock().len(), 2, "nothing is bound again");
    stop.cancel();
    thread.join().unwrap();
}

/// A run that ended as its node started again, before its worker was heard: the sockets of its
/// admission are gone once every worker that may hold them says so.
#[test]
fn what_a_silent_worker_may_serve_is_retired_once_it_is_heard() {
    let dir = tempfile::Builder::new()
        .prefix("fd")
        .tempdir_in("/tmp")
        .unwrap();
    let first = process(dir.path(), false);
    first.feeds.attach(Arc::clone(&first.supervisor));
    first.feeds.settle();
    let group = first.feeds.assign(SERVED, execution()).unwrap();
    let groups = first.supervisor.groups();
    let other = groups.iter().map(|g| g.0).find(|id| *id != group).unwrap();
    let served_by = |group: Uuid, binder: &Tracked| {
        worker_as(
            &management_socket(&dir.path().join("run"), &group),
            binder.clone(),
            group.as_bytes().to_vec(),
        )
    };
    let (binder, idle) = (Tracked::default(), Tracked::default());
    let one = served_by(group, &binder);
    let mut served = admission(SERVED.1);
    served.group = Some(group);
    first.plane.admit(&served).unwrap();
    wait("it is bound", || binder.bound.lock().len() == 1);
    first.plane.route_admissions(Arc::new(NoLink));
    drop(first);

    let again = process_that(dir.path(), |supervisor| {
        supervisor.recover();
        assert_eq!(supervisor.verify(&|_| false).silent, 2);
    });
    again.feeds.attach(Arc::clone(&again.supervisor));
    for _ in 0..2 {
        again.plane.retire(sandbox(), SERVED.0, SERVED.1).unwrap();
        assert!(again.retired.lock().is_empty(), "no worker was asked");
    }
    again.feeds.settle();
    wait("its worker closed it", || {
        again.feeds.maintain();
        binder.closed.lock().contains(&SERVED.1)
    });
    // The other worker may hold it as well, for all this process knows. Those that this process
    // prepared since hold nothing.
    assert!(again.supervisor.groups().len() > 2);
    assert!(again.retired.lock().is_empty());
    let two = served_by(other, &idle);
    wait("the last worker says that it holds nothing of it", || {
        again.feeds.maintain();
        again.retired.lock().contains(&SERVED)
    });
    // Every worker was heard now: one that nobody serves is gone at once.
    again.plane.retire(sandbox(), 4, 0x8000_0009).unwrap();
    assert!(again.retired.lock().contains(&(4, 0x8000_0009)));
    for (stop, thread) in [one, two] {
        stop.cancel();
        thread.join().unwrap();
    }
}

/// A worker that is slow as its node starts again may serve what it served: its executions are
/// placed in its group, and in no other.
#[test]
fn a_restart_leaves_the_executions_of_a_silent_worker_in_its_group() {
    let dir = tempfile::Builder::new()
        .prefix("fd")
        .tempdir_in("/tmp")
        .unwrap();
    let first = process(dir.path(), false);
    let groups: Vec<Uuid> = first.supervisor.groups().iter().map(|g| g.0).collect();
    drop(first);

    let again = process(dir.path(), true);
    let census = again.supervisor.census();
    assert_eq!(
        (census.silent, census.ready),
        (2, 2),
        "two more are prepared"
    );
    again.feeds.attach(Arc::clone(&again.supervisor));
    for (group, digit) in [(groups[0], 8), (groups[1], 9)] {
        let mut restated = admission_of(another(digit), 0x8000_0000 + u32::from(digit));
        restated.group = Some(group);
        again.plane.admit(&restated).unwrap();
        assert_eq!(again.supervisor.group_of(&another(digit)), Some(group));
    }
    // One recorded with a group that is gone goes to a ready one.
    let mut other = admission(SERVED.1);
    other.group = Some(Uuid::now_v7());
    again.plane.admit(&other).unwrap();
    let placed = again.supervisor.group_of(&execution()).unwrap();
    assert!(!groups.contains(&placed));
}

#[test]
fn an_execution_keeps_its_place_until_the_last_of_its_admissions_is_retired() {
    let setup = setup();
    let held = || setup.supervisor.executions_of(&setup.group);
    let (first, second) = ((4, 0x8000_0001), (4, 0x8000_0002));
    setup.feeds.assign(first, execution()).unwrap();
    // Closed and opened again in one run: two admissions and one place.
    setup.plane.admit(&admission(0x8000_0001)).unwrap();
    setup.plane.retire(sandbox(), 4, 0x8000_0001).unwrap();
    setup.feeds.assign(second, execution()).unwrap();
    setup.plane.admit(&admission(0x8000_0002)).unwrap();
    assert_eq!(held(), vec![execution()]);
    setup.feeds.confirm(first);
    assert_eq!(held(), vec![execution()], "its other admission is served");

    // A newer version closes its group meanwhile: it stops with the last admission alone.
    another_version_takes_over(&setup.supervisor);
    let stopped = || {
        setup.supervisor.tend(Instant::now());
        setup.launched.stops.load(Ordering::SeqCst)
    };
    setup.plane.retire(sandbox(), 4, 0x8000_0002).unwrap();
    assert_eq!((held().len(), stopped()), (1, 0), "retiring, not retired");
    setup.feeds.confirm(second);
    assert_eq!((held().len(), stopped()), (0, 1));
}

#[test]
fn an_admission_that_is_not_opened_gives_its_place_back() {
    let setup = setup();
    let held = || setup.supervisor.executions_of(&setup.group).len();
    for mark in 0x8000_0001..0x8000_0009 {
        setup.feeds.assign((4, mark), execution()).unwrap();
        setup.feeds.unassign((4, mark));
        assert_eq!(held(), 0);
    }
    // Another admission of the execution keeps the place.
    setup.feeds.assign((4, 0x8000_0010), execution()).unwrap();
    setup.feeds.assign((4, 0x8000_0011), execution()).unwrap();
    setup.feeds.unassign((4, 0x8000_0011));
    assert_eq!((held(), setup.feeds.counts()), (1, (1, 0)));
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
    assert_eq!(refused, "no ready egress worker group has a place");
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
    // The worker of one that is given up and not acknowledged is dialled anew.
    let connection = || {
        let state = setup.feeds.state.lock();
        let feed = &state.feeds[&setup.group];
        feed.connection.as_ref().map(|connection| connection.id)
    };
    let before = connection();
    assert!(before.is_some());
    setup.feeds.restate((4, 0x8000_0001));
    assert!(connection().is_some_and(|now| Some(now) != before));
    setup
        .feeds
        .transfer(
            &previous,
            &next,
            wire::PolicyTransferPhase::Publish,
            &[3; 16],
            deadline(),
        )
        .unwrap();
    setup.feeds.transferred((4, 0x8000_0001), (4, 0x8000_0002));
    // The replacement is served by the listeners of the admission it replaced.
    setup
        .feeds
        .await_served((4, 0x8000_0002), Instant::now())
        .unwrap();
    assert!(
        setup
            .feeds
            .await_served((4, 0x8000_0001), deadline())
            .is_err()
    );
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
        service.read().table(&key).entries().len() == 1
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
    assert_eq!(service.read().table(&key).entries().len(), 2);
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

/// Records each bind's mark, and the mark of each admission whose sockets closed.
#[derive(Clone, Default)]
struct Tracked {
    bound: Arc<Mutex<Vec<u32>>>,
    closed: Arc<Mutex<Vec<u32>>>,
}

struct Closes(u32, Arc<Mutex<Vec<u32>>>);

impl Drop for Closes {
    fn drop(&mut self) {
        self.1.lock().push(self.0);
    }
}

impl Binder for Tracked {
    fn bind(
        &self,
        _hub: Option<OwnedFd>,
        _jail: Option<&wire::NamespaceIdentity>,
        admission: &Arc<agentrun_egress::Admission>,
    ) -> Binding {
        let mark = admission.mark();
        self.bound.lock().push(mark);
        bound(Closes(mark, Arc::clone(&self.closed)))
    }
}

/// One control process's side of the groups recorded under a directory.
struct Process {
    supervisor: Arc<EgressSupervisor>,
    plane: Arc<NetPlane>,
    feeds: Arc<EgressFeeds>,
    retired: Arc<Mutex<Vec<Key>>>,
}

/// The feeds of one control process over the groups recorded under `dir`, taken back where
/// `recover` is set.
fn process(dir: &Path, recover: bool) -> Process {
    process_that(dir, |supervisor| {
        if recover {
            assert_eq!(supervisor.recover(), 2);
            supervisor.verify(&|group| super::answers(&dir.join("run"), group));
        }
    })
}

/// The feeds of one control process whose supervisor `begins` so before it prepares groups.
fn process_that(dir: &Path, begins: impl FnOnce(&EgressSupervisor)) -> Process {
    let supervisor = Arc::new(EgressSupervisor::new(
        dir.join("workers"),
        SupervisorSettings {
            max_executions: 2,
            max_processes: 4,
            spare_groups: 2,
        },
        "boot",
        Arc::new(Launched::default()),
    ));
    begins(&supervisor);
    supervisor.offer_version(WorkerVersion {
        version: "ab".repeat(32),
        binary: "cd".repeat(32),
    });
    supervisor.prepare_all();
    let plane = Arc::new(NetPlane::new(dir, Arc::new(NoLink)));
    let retired = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&retired);
    let feeds = EgressFeeds::new(
        dir.join("run"),
        Arc::clone(&plane),
        Arc::new(|| Ok(OwnedFd::from(tempfile::tempfile().unwrap()))),
        Arc::new(OnePolicy),
        Arc::new(move |key| told.lock().push(key)),
    );
    plane.route_admissions(Arc::clone(&feeds) as _);
    Process {
        supervisor,
        plane,
        feeds,
        retired,
    }
}

#[test]
fn a_restart_takes_each_admission_back_in_its_group_and_cuts_nothing_before_recovery_restated() {
    let dir = tempfile::Builder::new()
        .prefix("fd")
        .tempdir_in("/tmp")
        .unwrap();
    let run_dir = dir.path().join("run");
    let sandboxes = ["6v7", "6v8", "6v9"].map(|tail| {
        SandboxId::parse(&format!(
            "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw{tail}-n9x8y7w6"
        ))
        .unwrap()
    });
    let of = |index: usize| {
        let mut admission = admission(0x8000_0001 + index as u32);
        admission.sandbox = sandboxes[index];
        admission
    };
    let execution = |index: usize| ExecutionKey {
        epoch: 4,
        sandbox: sandboxes[index],
        generation: 2,
    };

    // The first process: two executions fill one group, and the third goes to the other.
    let Process {
        supervisor,
        plane,
        feeds,
        ..
    } = process(dir.path(), false);
    feeds.attach(Arc::clone(&supervisor));
    feeds.settle();
    let mut workers = Vec::new();
    let mut tracked = Vec::new();
    for (group, ..) in supervisor.groups() {
        let binder = Tracked::default();
        workers.push(worker_as(
            &management_socket(&run_dir, &group),
            binder.clone(),
            group.as_bytes().to_vec(),
        ));
        tracked.push((group, binder));
    }
    for index in 0..3 {
        plane.admit(&of(index)).unwrap();
    }
    let full = supervisor.group_of(&execution(0)).unwrap();
    let other = supervisor.group_of(&execution(2)).unwrap();
    assert_eq!(supervisor.group_of(&execution(1)), Some(full));
    assert_ne!(other, full);
    let binder = |group: Uuid| {
        tracked
            .iter()
            .find(|(id, _)| *id == group)
            .unwrap()
            .1
            .clone()
    };
    wait("every admission is bound", || {
        binder(full).bound.lock().len() == 2 && binder(other).bound.lock().len() == 1
    });

    // The process ends: its connections with it. The workers serve on.
    plane.route_admissions(Arc::new(NoLink));
    drop((supervisor, plane, feeds));

    // The next process takes the groups back, and each execution in the group that serves it.
    let Process {
        supervisor,
        plane,
        feeds,
        retired,
    } = process(dir.path(), true);
    feeds.attach(Arc::clone(&supervisor));
    for index in 0..3 {
        let group = if index == 2 { other } else { full };
        assert_eq!(supervisor.group_of(&execution(index)), Some(group));
    }
    // The first state names what the workers serve: nothing is cut before recovery restated.
    assert_eq!(feeds.maintain(), 2);
    // Recovery restates the third admission, retires the second, and knows nothing of the
    // first.
    plane.admit(&of(2)).unwrap();
    plane.admit(&of(1)).unwrap();
    plane.retire(sandboxes[1], 4, 0x8000_0002).unwrap();
    wait("the retirement is confirmed", || {
        retired.lock().contains(&(4, 0x8000_0002))
    });
    assert_eq!(*binder(full).closed.lock(), vec![0x8000_0002]);
    assert!(binder(other).closed.lock().is_empty());
    assert_eq!(
        binder(other).bound.lock().len(),
        1,
        "an admission stated again as it is served is not bound again"
    );
    assert_eq!(
        binder(full).bound.lock().len(),
        2,
        "no admission moved to another group"
    );
    // Recovery ended: what a worker serves beyond the node's admissions goes.
    assert_eq!(feeds.settle(), 1);
    wait("the admission nothing holds is retired", || {
        binder(full).closed.lock().contains(&0x8000_0001)
    });
    // Its place is free once its worker says that it is gone, and not before.
    wait("its place is free", || {
        supervisor.executions_of(&full).is_empty()
    });
    assert!(retired.lock().contains(&(4, 0x8000_0001)));
    assert_eq!(supervisor.executions_of(&other), vec![execution(2)]);
    assert!(binder(other).closed.lock().is_empty());
    for (stop, thread) in workers {
        stop.cancel();
        thread.join().unwrap();
    }
}
