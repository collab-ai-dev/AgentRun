use std::sync::Arc;
use std::time::Instant;

use agentrun_error::BoxError;
use agentrun_identity::{SandboxId, Uuid};
use parking_lot::Mutex;

use super::{
    AssignRefusal, EgressSupervisor, ExecutionKey, GroupCensus, SILENT_FOR, SupervisorSettings,
    Verified, WorkerGroup, WorkerLauncher, WorkerVersion,
};

#[derive(Default)]
struct Launches {
    started: Mutex<Vec<WorkerGroup>>,
    stopped: Mutex<Vec<String>>,
    refuse: Mutex<bool>,
    /// Whether no unit stops.
    stuck: Mutex<bool>,
    /// The units the service manager says have no process.
    gone: Mutex<Vec<String>>,
}

impl WorkerLauncher for Launches {
    fn unit_of(&self, id: &Uuid) -> String {
        format!("agentrun-egress-{id}.service")
    }

    fn start(&self, group: &WorkerGroup) -> Result<(), BoxError> {
        if *self.refuse.lock() {
            return Err(BoxError::new(crate::error::EngineError::invalid(
                "the service manager refused",
            )));
        }
        self.started.lock().push(group.clone());
        Ok(())
    }

    fn stop(&self, unit: &str) -> Result<(), BoxError> {
        if *self.stuck.lock() {
            return Err(BoxError::new(crate::error::EngineError::invalid(
                "the unit does not stop",
            )));
        }
        self.stopped.lock().push(unit.to_owned());
        Ok(())
    }

    fn is_gone(&self, unit: &str) -> bool {
        self.gone.lock().iter().any(|gone| gone == unit)
    }
}

fn version(n: u8) -> WorkerVersion {
    WorkerVersion {
        version: format!("{n:02x}").repeat(32),
        binary: "ab".repeat(32),
    }
}

fn execution(generation: u64) -> ExecutionKey {
    ExecutionKey {
        epoch: 1,
        sandbox: SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6")
            .unwrap_or_else(|_| unreachable!()),
        generation,
    }
}

fn supervisor(dir: &std::path::Path, launches: &Arc<Launches>, spares: usize) -> EgressSupervisor {
    in_boot("boot-1", dir, launches, spares)
}

fn in_boot(
    boot: &str,
    dir: &std::path::Path,
    launches: &Arc<Launches>,
    spares: usize,
) -> EgressSupervisor {
    EgressSupervisor::new(
        dir,
        SupervisorSettings {
            max_executions: 2,
            max_processes: 8,
            spare_groups: spares,
        },
        boot,
        Arc::clone(launches) as Arc<dyn WorkerLauncher>,
    )
}

#[test]
fn an_assignment_takes_a_prepared_place_and_starts_nothing() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    let supervisor = supervisor(dir.path(), &launches, 1);
    assert_eq!(
        supervisor.assign(execution(1)),
        Err(AssignRefusal::NoVersion)
    );
    supervisor.offer_version(version(1));
    assert_eq!(
        supervisor.prepare_all(),
        1,
        "the candidate prepares one group"
    );
    assert_eq!(supervisor.active(), Some(version(1)));
    let started = launches.started.lock().len();
    let group = supervisor
        .assign(execution(1))
        .unwrap_or_else(|_| unreachable!());
    assert_eq!(
        supervisor.assign(execution(1)),
        Ok(group),
        "one place an execution"
    );
    assert_eq!(supervisor.assign(execution(2)), Ok(group));
    assert_eq!(
        supervisor.assign(execution(3)),
        Err(AssignRefusal::NoPlace),
        "a full group refuses before the gates open"
    );
    assert_eq!(
        launches.started.lock().len(),
        started,
        "no process on the create path"
    );
    // Off the create path the spares come back, one group at a time.
    assert_eq!(supervisor.prepare_all(), 1);
    assert!(supervisor.assign(execution(3)).is_ok());
    supervisor.release(&execution(1));
    assert!(
        supervisor.assign(execution(4)).is_ok(),
        "a released place is taken again"
    );
}

#[test]
fn a_new_version_takes_over_once_prepared_and_old_groups_stop_after_their_last_execution() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    let supervisor = supervisor(dir.path(), &launches, 1);
    supervisor.offer_version(version(1));
    supervisor.prepare_all();
    let old = supervisor
        .assign(execution(1))
        .unwrap_or_else(|_| unreachable!());
    supervisor.offer_version(version(2));
    assert_eq!(supervisor.prepare_all(), 1);
    assert_eq!(supervisor.active(), Some(version(2)));
    let new = supervisor
        .assign(execution(2))
        .unwrap_or_else(|_| unreachable!());
    assert_ne!(new, old, "an old group takes no new execution");
    assert!(
        launches.stopped.lock().is_empty(),
        "the old group serves on"
    );
    supervisor.release(&execution(1));
    assert!(
        launches.stopped.lock().is_empty(),
        "whoever releases a place waits for no process"
    );
    supervisor.tend(Instant::now());
    assert_eq!(
        launches.stopped.lock().len(),
        1,
        "stopped after its last execution"
    );
    assert!(supervisor.groups().iter().all(|(id, ..)| *id != old));
}

#[test]
fn a_failed_candidate_is_not_tried_again_and_the_active_version_serves_on() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    let supervisor = supervisor(dir.path(), &launches, 1);
    supervisor.offer_version(version(1));
    supervisor.prepare_all();
    *launches.refuse.lock() = true;
    supervisor.offer_version(version(2));
    assert_eq!(supervisor.prepare_all(), 0);
    assert_eq!(supervisor.active(), Some(version(1)));
    *launches.refuse.lock() = false;
    supervisor.offer_version(version(2));
    assert_eq!(
        supervisor.prepare_all(),
        0,
        "the failed candidate waits for a new version"
    );
    assert!(supervisor.assign(execution(1)).is_ok());
}

/// A refused start may leave its unit behind (a service manager that made the unit and saw its
/// first start fail restarts it by its policy), and the group's record is the only thing that
/// names it: the unit is stopped before the record goes.
#[test]
fn a_refused_start_stops_the_unit_it_may_have_left() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    let supervisor = supervisor(dir.path(), &launches, 1);
    *launches.refuse.lock() = true;
    supervisor.offer_version(version(1));
    assert_eq!(supervisor.prepare_all(), 0);
    let stopped = launches.stopped.lock().clone();
    assert_eq!(stopped.len(), 1, "the refused group's unit is stopped");
    assert!(stopped[0].starts_with("agentrun-egress-"));
    let records = std::fs::read_dir(dir.path().join("groups"))
        .map(|entries| entries.count())
        .unwrap_or(0);
    assert_eq!(records, 0, "no record outlives the refused start");
}

#[test]
fn a_restart_takes_every_recorded_group_back_under_its_version() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    {
        let first = supervisor(dir.path(), &launches, 2);
        first.offer_version(version(1));
        assert_eq!(first.prepare_all(), 2);
    }
    std::fs::write(dir.path().join("groups").join("junk.json"), b"{}")
        .unwrap_or_else(|_| unreachable!());
    let again = supervisor(dir.path(), &launches, 2);
    assert_eq!(again.recover(), 2, "the invalid record is skipped");
    assert_eq!(again.active(), Some(version(1)));
    assert!(!again.has_place(), "a record says nothing of its process");
    assert_eq!(again.verify(&|_| true).answered, 2);
    again.offer_version(version(1));
    assert_eq!(again.prepare_all(), 0, "the spares are there already");
    assert!(again.assign(execution(1)).is_ok());
}

#[test]
fn a_restart_takes_an_execution_back_in_the_group_that_serves_it_whatever_its_version() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    let (old, new) = {
        let first = supervisor(dir.path(), &launches, 1);
        first.offer_version(version(1));
        first.prepare_all();
        let old = first
            .assign(execution(1))
            .unwrap_or_else(|_| unreachable!());
        first.offer_version(version(2));
        first.prepare_all();
        let new = first
            .assign(execution(2))
            .unwrap_or_else(|_| unreachable!());
        (old, new)
    };
    let again = supervisor(dir.path(), &launches, 1);
    assert_eq!(again.recover(), 2);
    assert_eq!(again.verify(&|_| true).answered, 2);
    assert_eq!(again.active(), Some(version(2)));
    assert!(
        !again.adopt(execution(1), Uuid::now_v7()),
        "no place in a group nothing records"
    );
    assert!(again.adopt(execution(1), old));
    assert!(again.adopt(execution(1), old), "one place an execution");
    assert!(
        !again.adopt(execution(1), new),
        "an execution does not move to another group"
    );
    assert_eq!(again.group_of(&execution(1)), Some(old));
    assert_eq!(
        again.assign(execution(1)),
        Ok(old),
        "an admission of the execution finds the place it has"
    );
    assert_eq!(
        again.assign(execution(3)),
        Ok(new),
        "a new execution goes to the active version"
    );
    let stopped = launches.stopped.lock().len();
    assert_eq!(
        again.recovered(),
        0,
        "an older group that serves an execution is not idle, and no group of the active version is"
    );
    again.tend(Instant::now());
    assert_eq!(launches.stopped.lock().len(), stopped);
    again.release(&execution(1));
    again.tend(Instant::now());
    assert_eq!(
        launches.stopped.lock().len(),
        stopped + 1,
        "the older group taken back stops after its last execution"
    );
    assert!(again.groups().iter().all(|(id, ..)| *id != old));
}

#[test]
fn a_restart_stops_the_older_groups_that_serve_nothing() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    let (old, new) = {
        let first = supervisor(dir.path(), &launches, 1);
        first.offer_version(version(1));
        first.prepare_all();
        let old = first
            .assign(execution(1))
            .unwrap_or_else(|_| unreachable!());
        first.offer_version(version(2));
        first.prepare_all();
        let new = first
            .assign(execution(2))
            .unwrap_or_else(|_| unreachable!());
        (old, new)
    };
    let again = supervisor(dir.path(), &launches, 1);
    assert_eq!(again.recover(), 2);
    // Nothing was taken back in the older group: its worker serves no execution.
    let stopped = launches.stopped.lock().len();
    assert_eq!(again.recovered(), 1);
    again.tend(Instant::now());
    assert_eq!(launches.stopped.lock().len(), stopped + 1);
    let left: Vec<Uuid> = again.groups().iter().map(|(id, ..)| *id).collect();
    assert_eq!(left, vec![new]);
    assert!(!left.contains(&old));
    assert_eq!(again.recovered(), 0);
}

#[test]
fn a_place_exists_only_in_a_prepared_group_of_the_active_version_with_room() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    let supervisor = supervisor(dir.path(), &launches, 1);
    assert!(!supervisor.has_place(), "no version is active");
    supervisor.offer_version(version(1));
    assert!(!supervisor.has_place(), "a candidate takes no execution");
    assert!(matches!(supervisor.prepare(), Ok(true)));
    assert!(supervisor.has_place());
    for generation in [1, 2] {
        assert!(supervisor.assign(execution(generation)).is_ok());
    }
    assert!(!supervisor.has_place(), "the one group is full");
    let group = supervisor.groups()[0].0;
    supervisor.release(&execution(1));
    assert!(supervisor.has_place());
    supervisor.set_ready(&group, false);
    assert!(!supervisor.has_place(), "a silent group takes nothing");
    assert_eq!(
        supervisor.assign(execution(2)),
        Ok(group),
        "an execution keeps its place in it"
    );
    supervisor.set_ready(&group, true);
    assert!(supervisor.has_place());
}

/// No process outlives a boot of the host, so a record of an earlier one names nothing: it is no
/// group, no spare and no version.
#[test]
fn a_reboot_of_the_host_leaves_no_group() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    let first = supervisor(dir.path(), &launches, 2);
    first.offer_version(version(1));
    assert_eq!(first.prepare_all(), 2);
    let started = launches.started.lock().len();

    let after = in_boot("boot-2", dir.path(), &launches, 2);
    assert_eq!(after.recover(), 0);
    assert_eq!((after.active(), after.has_place()), (None, false));
    let records = || std::fs::read_dir(dir.path().join("groups")).map_or(0, Iterator::count);
    assert_eq!(records(), 0);
    after.offer_version(version(1));
    assert_eq!(after.prepare_all(), 2, "the spares are started anew");
    assert!(after.has_place());
    assert_eq!((launches.started.lock().len(), records()), (started + 2, 2));
}

/// The groups of one boot whose processes are gone: each is started again under its own name and
/// version, one that does not start is dropped, and one that may live is left alone.
#[test]
fn a_start_asks_each_worker_and_starts_the_gone_ones_again() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    let first = supervisor(dir.path(), &launches, 3);
    first.offer_version(version(1));
    assert_eq!(first.prepare_all(), 3);
    let groups = launches.started.lock().clone();
    launches.started.lock().clear();

    let again = supervisor(dir.path(), &launches, 3);
    assert_eq!(again.recover(), 3);
    // The first answers, the second is gone, the third may live.
    launches.gone.lock().push(groups[1].unit.clone());
    let verified = again.verify(&|group| group.id == groups[0].id);
    assert_eq!(
        verified,
        Verified {
            answered: 1,
            started: 1,
            silent: 1,
            dropped: 0,
        }
    );
    assert_eq!(*launches.started.lock(), vec![groups[1].clone()]);
    assert!(launches.stopped.lock().is_empty());
    let census = again.census();
    assert_eq!((census.ready, census.silent, census.free), (2, 1, 4));
    // Nobody dialled it before recovery ended: until then its silence says nothing.
    again.tend(Instant::now() + SILENT_FOR * 4);
    assert_eq!(again.groups().len(), 3);
    // What the silent one serves is its own still.
    assert!(again.adopt(execution(1), groups[2].id));
    assert_eq!(again.assign(execution(1)), Ok(groups[2].id));
    assert!((2..6).all(|n| again.assign(execution(n)) != Ok(groups[2].id)));
    again.recovered();
    again.tend(Instant::now());
    assert!(launches.stopped.lock().is_empty());
    again.tend(Instant::now() + SILENT_FOR);
    assert_eq!(*launches.stopped.lock(), vec![groups[2].unit.clone()]);

    // A process that is gone and does not start leaves no group.
    let last = supervisor(dir.path(), &launches, 3);
    last.recover();
    *launches.refuse.lock() = true;
    *launches.gone.lock() = groups.iter().map(|group| group.unit.clone()).collect();
    assert_eq!(last.verify(&|_| false).dropped, 3);
    assert_eq!((last.census().stopping, last.groups().len()), (3, 0));
    last.tend(Instant::now());
    assert_eq!(last.census(), GroupCensus::default());
}

#[test]
fn many_slow_workers_are_asked_at_once() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    let first = supervisor(dir.path(), &launches, 8);
    first.offer_version(version(1));
    assert_eq!(first.prepare_all(), 8);
    let again = supervisor(dir.path(), &launches, 8);
    again.recover();
    let asking = std::sync::Barrier::new(8);
    // Each answer waits until all are asked: one after another would never end.
    let verified = again.verify(&|_| {
        asking.wait();
        true
    });
    assert_eq!(verified.answered, 8);
}

/// A worker that is not heard keeps its executions, and new ones go elsewhere. After the
/// watchdog's time and more its group gets a new process under its own name.
#[test]
fn a_silent_worker_takes_nothing_new_and_gets_a_new_process_in_the_end() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    let supervisor = supervisor(dir.path(), &launches, 1);
    supervisor.offer_version(version(1));
    supervisor.prepare_all();
    let group = supervisor
        .assign(execution(1))
        .unwrap_or_else(|_| unreachable!());
    supervisor.set_ready(&group, false);
    assert_eq!(supervisor.prepare_all(), 1, "a spare takes the new ones");
    assert_ne!(supervisor.assign(execution(2)), Ok(group));
    let silent = Instant::now();

    supervisor.tend(silent + SILENT_FOR / 2);
    assert!(launches.stopped.lock().is_empty(), "it is left its time");
    launches.started.lock().clear();
    supervisor.tend(silent + SILENT_FOR + SILENT_FOR / 5);
    let unit = format!("agentrun-egress-{group}.service");
    assert_eq!(*launches.stopped.lock(), vec![unit.clone()]);
    let started: Vec<String> = launches
        .started
        .lock()
        .iter()
        .map(|g| g.unit.clone())
        .collect();
    assert_eq!(started, vec![unit]);
    assert_eq!(supervisor.executions_of(&group), vec![execution(1)]);
    assert_eq!(supervisor.census().silent, 0);
}

#[test]
fn silent_spares_are_replaced_within_a_bound_and_go() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    let supervisor = supervisor(dir.path(), &launches, 2);
    supervisor.offer_version(version(1));
    assert_eq!(supervisor.prepare_all(), 2);
    let silence_all = || {
        for (group, ..) in supervisor.groups() {
            supervisor.set_ready(&group, false);
        }
    };
    silence_all();
    assert_eq!(supervisor.prepare_all(), 2, "each is replaced once");
    silence_all();
    // A version whose workers end as they start costs no more processes than these.
    assert_eq!(supervisor.prepare_all(), 0);
    assert_eq!(supervisor.groups().len(), 4);
    supervisor.tend(Instant::now() + SILENT_FOR);
    assert_eq!(supervisor.groups().len(), 0, "silent and empty: gone");
    assert_eq!(supervisor.prepare_all(), 2);
    assert!(supervisor.has_place());
}

/// The record is what names a process to a restart, so it stays until the process is gone.
#[test]
fn a_worker_that_does_not_stop_is_stopped_again() {
    let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
    let launches = Arc::new(Launches::default());
    let supervisor = supervisor(dir.path(), &launches, 1);
    supervisor.offer_version(version(1));
    supervisor.prepare_all();
    *launches.stuck.lock() = true;
    supervisor.offer_version(version(2));
    supervisor.prepare_all();
    let records = || std::fs::read_dir(dir.path().join("groups")).map_or(0, Iterator::count);
    for _ in 0..2 {
        supervisor.tend(Instant::now());
        assert_eq!((supervisor.census().stopping, records()), (1, 2));
    }
    *launches.stuck.lock() = false;
    supervisor.tend(Instant::now());
    assert_eq!((supervisor.census().stopping, records()), (0, 1));
}
