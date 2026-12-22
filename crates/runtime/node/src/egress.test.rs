use std::sync::Arc;

use agentrun_error::BoxError;
use agentrun_identity::{SandboxId, Uuid};
use parking_lot::Mutex;

use super::{
    AssignRefusal, EgressSupervisor, ExecutionKey, SupervisorSettings, WorkerGroup, WorkerLauncher,
    WorkerVersion,
};

#[derive(Default)]
struct Launches {
    started: Mutex<Vec<WorkerGroup>>,
    stopped: Mutex<Vec<String>>,
    refuse: Mutex<bool>,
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
        self.stopped.lock().push(unit.to_owned());
        Ok(())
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
    EgressSupervisor::new(
        dir,
        SupervisorSettings {
            max_executions: 2,
            max_processes: 8,
            spare_groups: spares,
        },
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
        again.stop_idle(),
        0,
        "an older group that serves an execution is not idle, and no group of the active version is"
    );
    assert_eq!(launches.stopped.lock().len(), stopped);
    again.release(&execution(1));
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
    assert_eq!(again.stop_idle(), 1);
    assert_eq!(launches.stopped.lock().len(), stopped + 1);
    let left: Vec<Uuid> = again.groups().iter().map(|(id, ..)| *id).collect();
    assert_eq!(left, vec![new]);
    assert!(!left.contains(&old));
    assert_eq!(again.stop_idle(), 0);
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
    supervisor.mark_unhealthy(&group);
    assert!(!supervisor.has_place(), "an unhealthy group takes nothing");
}
