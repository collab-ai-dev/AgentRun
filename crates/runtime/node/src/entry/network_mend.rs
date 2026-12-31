//! What the node owes the networks of its running sandboxes: a step that did not hold is done
//! again until it does.
//!
//! - A run with no open admission: one that goes on after a capture, that a restart adopted, or
//!   that a new mark epoch admits again, and whose admission did not open. Its binding says
//!   `pending`, with the reason, until one opens; then the guest gets the live mounts it could
//!   not be asked for without a network.
//! - An open admission that forwards to a live mount's server where it listened before it ended:
//!   the server that was started again listens elsewhere. The guest's mount stays as it is.
//! - An open admission that the network plane did not take back after a restart.
//! - A run whose slot is gone, with the namespace it was in or by a hand: its VMM took the
//!   slot's queue as it was spawned, so no admission can reach its guest again. The node pauses
//!   the sandbox and resumes it, and the new run has a slot of its own.
//! - A binding `closing`: the kernel refused the close of a live update that failed, so a gate of
//!   it may pass still.
//! - A binding `transferring` once a restart ended: the kernel had committed a live update whose
//!   publication the previous process did not see. It is `applied` when the egress worker serves
//!   the replacement, which it is stated as every other admission is.
//! - A binding whose network a resume opened again after its close: it stands as recorded.
//!
//! A pass each second takes the sandboxes that are due, at most [`MOST`], each under its lock,
//! which it does not wait for. One that is not done is due again after [`AGAIN`]'s first, then
//! twice as long, its second at most.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::{OperationId, SandboxId, SemanticDigest};
use agentrun_mounts::live::GuestLiveMount;
use agentrun_net::{AdmissionPhase, NET_METRICS};
use agentrun_node_store::{NodeState, SandboxEntry};
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::engine::{Core, Engine, SandboxGuard};
use crate::entry::Mutation;
use crate::entry::admit::{
    Forwards, binding_of, close_admission, reopen_admission_with, section_of, standing,
};
use crate::entry::reads::BindingPhase;
use crate::entry::toolkits::row_toolkits;
use crate::error::Result;
use crate::metrics::METRICS;
use crate::restore::guest_failure;
use crate::subsystems::{GuestTarget, MountedLive};

/// The most sandboxes a pass takes.
const MOST: usize = 8;

/// How long after a try the next is due: at first, and at most.
const AGAIN: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(30));

/// How often the pass runs.
pub(crate) const EVERY: Duration = Duration::from_secs(1);

/// How long the guest has for each mount a pass asks it for.
const GUEST_BOUND: Duration = Duration::from_secs(10);

/// The mounts a guest that runs should have and may not: a capture had it unmount some, or its
/// network was not there to mount them through. Each is mounted where it is not yet, so one the
/// guest has after all is asked for with no harm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct OwedMounts {
    /// Its live mounts, whose servers may have to be acquired first.
    pub(crate) live: bool,
    /// Its scratch disks, which a capture parked.
    pub(crate) scratch: bool,
    /// The exports under its export path.
    pub(crate) exports: bool,
    /// The way to its live mounts' servers, one of which moved. The guest is asked nothing.
    pub(crate) moved: bool,
}

impl OwedMounts {
    pub(crate) fn is_none(self) -> bool {
        self == OwedMounts::default()
    }

    fn and(self, other: OwedMounts) -> OwedMounts {
        OwedMounts {
            live: self.live || other.live,
            scratch: self.scratch || other.scratch,
            exports: self.exports || other.exports,
            moved: self.moved || other.moved,
        }
    }
}

#[derive(Debug)]
struct Owed {
    due: Instant,
    wait: Duration,
    /// Why the run has no network, where that is what is owed.
    missing: Option<String>,
    mounts: OwedMounts,
}

/// The sandboxes whose network is owed something, or whose guest is owed mounts.
#[derive(Debug, Default)]
pub(crate) struct NetworkMends {
    owed: Mutex<AHashMap<SandboxId, Owed>>,
}

impl NetworkMends {
    /// The live update of the network of `sandbox` is not settled: its row says how it stands.
    pub(crate) fn owe(&self, sandbox: SandboxId) {
        self.put(sandbox, |_| {});
    }

    /// The run of `sandbox` goes on with no network, for `reason`, and without `mounts`.
    pub(crate) fn owe_network(&self, sandbox: SandboxId, reason: String, mounts: OwedMounts) {
        self.put(sandbox, |owed| {
            owed.missing = Some(reason);
            owed.mounts = owed.mounts.and(mounts);
        });
    }

    /// The guest of `sandbox` runs on without `mounts`.
    pub(crate) fn owe_mounts(&self, sandbox: SandboxId, mounts: OwedMounts) {
        if !mounts.is_none() {
            self.put(sandbox, |owed| owed.mounts = owed.mounts.and(mounts));
        }
    }

    fn put(&self, sandbox: SandboxId, write: impl FnOnce(&mut Owed)) {
        let mut owed = self.owed.lock();
        let entry = owed.entry(sandbox).or_insert_with(|| Owed {
            due: Instant::now(),
            wait: AGAIN.0,
            missing: None,
            mounts: OwedMounts::default(),
        });
        (entry.due, entry.wait) = (Instant::now(), AGAIN.0);
        write(entry);
        observe(&owed);
    }

    /// Why the run of `sandbox` has no network now, where it has none.
    pub(crate) fn missing(&self, sandbox: &SandboxId) -> Option<String> {
        self.owed.lock().get(sandbox)?.missing.clone()
    }

    /// The mounts the guest of `sandbox` waits for.
    pub(crate) fn mounts(&self, sandbox: &SandboxId) -> OwedMounts {
        let owed = self.owed.lock();
        owed.get(sandbox)
            .map(|owed| owed.mounts)
            .unwrap_or_default()
    }

    /// The run of `sandbox`, which is owed something already, has no network for `reason`. Its
    /// next try comes as it would have.
    fn lost(&self, sandbox: &SandboxId, reason: String) {
        let mut owed = self.owed.lock();
        if let Some(owed) = owed.get_mut(sandbox) {
            owed.missing = Some(reason);
        }
        observe(&owed);
    }

    /// The guest of `sandbox` has what it was owed but `left`.
    fn left(&self, sandbox: &SandboxId, left: OwedMounts) {
        let mut owed = self.owed.lock();
        if let Some(owed) = owed.get_mut(sandbox) {
            owed.mounts = left;
        }
        observe(&owed);
    }

    /// The run of `sandbox` has a network. The mounts its guest waits for are owed still.
    pub(crate) fn opened(&self, sandbox: &SandboxId) {
        let mut owed = self.owed.lock();
        if let Some(held) = owed.get_mut(sandbox) {
            held.missing = None;
            if held.mounts.is_none() {
                owed.remove(sandbox);
            }
            observe(&owed);
        }
    }

    /// The run of `sandbox` is owed nothing, or it has no run any more.
    pub(crate) fn done(&self, sandbox: &SandboxId) {
        let mut owed = self.owed.lock();
        if owed.remove(sandbox).is_some() {
            observe(&owed);
        }
    }

    /// The network of `sandbox` was closed by decision. What its guest did not mount waits for
    /// the update that opens another.
    pub(crate) fn closed(&self, sandbox: &SandboxId) {
        if self.mounts(sandbox).is_none() {
            self.done(sandbox);
        }
    }

    /// The next try of `sandbox` comes with the next pass: another call held it.
    fn soon(&self, sandbox: &SandboxId, now: Instant) {
        if let Some(owed) = self.owed.lock().get_mut(sandbox) {
            (owed.due, owed.wait) = (now + EVERY, AGAIN.0);
        }
    }

    /// At most `most` sandboxes that are due at `now`, those that waited longest first. Each is
    /// due again later, unless it is done.
    fn due(&self, now: Instant, most: usize) -> Vec<SandboxId> {
        let mut owed = self.owed.lock();
        let waiting = owed.iter().filter(|(_, owed)| owed.due <= now);
        let mut due: Vec<_> = waiting
            .map(|(sandbox, owed)| (owed.due, *sandbox))
            .collect();
        due.sort_unstable_by_key(|(due, _)| *due);
        due.truncate(most);
        for (_, sandbox) in &due {
            if let Some(owed) = owed.get_mut(sandbox) {
                owed.due = now + owed.wait;
                owed.wait = (owed.wait * 2).min(AGAIN.1);
            }
        }
        due.into_iter().map(|(_, sandbox)| sandbox).collect()
    }
}

/// Counts the runs with no network, and those that lack mounts.
fn observe(owed: &AHashMap<SandboxId, Owed>) {
    let missing = owed.values().filter(|owed| owed.missing.is_some()).count();
    NET_METRICS.runs_without_network(missing);
    let unmounted = owed.values().filter(|owed| !owed.mounts.is_none()).count();
    METRICS
        .runs_without_mounts
        .set(i64::try_from(unmounted).unwrap_or(i64::MAX));
}

/// At the end of recovery: every running sandbox whose binding an earlier process left closing
/// or transferring, and every one whose run has no open admission.
pub(crate) fn owe_at_start<D: Driver + 'static>(core: &Core<D>) {
    for entry in core.store.live_rows() {
        let sandbox = entry.sandbox_id;
        let Some(section) = section_of(&entry).filter(|_| entry.state == NodeState::Running) else {
            continue;
        };
        if section
            .update
            .as_ref()
            .is_some_and(|update| update.in_flight())
        {
            core.network_mends.owe(sandbox);
        }
        if section.is_closed() || core.network_mends.missing(&sandbox).is_some() {
            continue;
        }
        let open = standing(core, &sandbox)
            .is_ok_and(|held| held.is_some_and(|(phase, _)| phase == AdmissionPhase::Open));
        if !open {
            let reason = "its network was not open as the node started".to_owned();
            core.network_mends
                .owe_network(sandbox, reason, OwedMounts::default());
        }
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The servers of live mounts of `sandboxes` listen on other ports than when their runs were
    /// given their networks: each network is to forward there.
    pub fn live_servers_moved(&self, sandboxes: impl IntoIterator<Item = SandboxId>) {
        for sandbox in sandboxes {
            let moved = OwedMounts {
                moved: true,
                ..OwedMounts::default()
            };
            self.core.network_mends.owe_mounts(sandbox, moved);
        }
    }

    /// One pass over the runs that are owed a network, a step of one or mounts, and are due;
    /// answers those done.
    pub fn mend_networks(&self) -> usize {
        self.mend_networks_at(Instant::now())
    }

    pub(crate) fn mend_networks_at(&self, now: Instant) -> usize {
        let core = &self.core;
        let mut done = 0;
        for sandbox in core.network_mends.due(now, MOST) {
            let Some(lock) = core.locks.try_acquire(sandbox) else {
                core.network_mends.soon(&sandbox, now);
                continue;
            };
            if let Some(entry) = self.without_slot(&sandbox) {
                done += usize::from(self.run_anew(&entry, lock));
                continue;
            }
            match self.mend_network(sandbox) {
                Ok(true) => {
                    core.network_mends.done(&sandbox);
                    done += 1;
                }
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "a running sandbox lacks its network or a mount: it is tried again");
                }
            }
        }
        done
    }

    /// The row of `sandbox`, whose lock is held, where it runs with no network and never will have
    /// one: its slot is gone.
    fn without_slot(&self, sandbox: &SandboxId) -> Option<Arc<SandboxEntry>> {
        let core = &self.core;
        core.network_mends.missing(sandbox)?;
        let entry = core.row(sandbox)?;
        let generation = entry.record.execution_generation;
        let runs = core.live.filed(sandbox).map(|(_, runs)| runs) == Some(generation);
        let lost = || core.network.lost_slot(*sandbox, generation.0);
        let networked = binding_of(&entry).is_some();
        (entry.state == NodeState::Running && runs && networked && lost()).then_some(entry)
    }

    /// Pauses the sandbox of `entry`, whose lock is `held`, and resumes it: its memory stays, and
    /// its new run has a network. Whether it runs so.
    fn run_anew(&self, entry: &Arc<SandboxEntry>, held: SandboxGuard) -> bool {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        tracing::error!(%sandbox, "the network slot of a run is gone: the sandbox is paused and resumed over another");
        METRICS.network_slots_lost_total.inc();
        let paused = self.pause_without_network(entry);
        drop(held);
        let Some(execution) = entry.record.execution_id.filter(|_| paused) else {
            return false;
        };
        core.network_mends.done(&sandbox);
        // The operation of a request that meets the paused run: the two are one resume.
        let tenancy = entry.record.tenancy.0;
        let operation = OperationId::traffic_resume(sandbox, tenancy, execution);
        let mutation = Mutation {
            operation_id: operation,
            digest: SemanticDigest::of_bytes(operation.uuid().as_bytes()),
            run: Some(execution),
        };
        match self.resume(sandbox, mutation) {
            Ok(_) => true,
            Err(error) => {
                tracing::error!(%sandbox, %error, "a sandbox paused for its lost network was not resumed: it stays paused");
                false
            }
        }
    }

    /// Does what the run of `sandbox` is owed, whose lock is held; whether nothing is left.
    fn mend_network(&self, sandbox: SandboxId) -> Result<bool> {
        let core = &self.core;
        // Whether it runs is not known yet.
        if core.is_unheld(&sandbox) {
            return Ok(false);
        }
        // A run that stopped closed its network, and its next one opens it.
        let Some(entry) = core.row(&sandbox).filter(|entry| {
            let generation = entry.record.execution_generation;
            let filed = core.live.filed(&sandbox);
            entry.state == NodeState::Running && filed.is_some_and(|(_, runs)| runs == generation)
        }) else {
            return Ok(true);
        };
        let mut owed = core.network_mends.mounts(&sandbox);
        // The scratch disks first: they hang on no network.
        if owed.scratch {
            self.mend_scratch(&entry)?;
            owed.scratch = false;
            core.network_mends.left(&sandbox, owed);
        }
        if (owed.live || owed.exports || owed.moved) && !core.mounts.reconciled() {
            return Ok(false);
        }
        let Some(section) = section_of(&entry) else {
            return Ok(true);
        };
        let missing = core.network_mends.missing(&sandbox).is_some();
        let mut servers = None;
        if (missing || owed.live || owed.moved) && !section.is_closed() {
            servers = self.mend_admission(&entry, missing, owed.live || owed.moved)?;
        }
        if owed.moved {
            // A closed network is given the servers as they are when it opens.
            owed.moved = false;
            core.network_mends.left(&sandbox, owed);
        }
        let Some(phase) = section.update.as_ref().map(|update| update.phase) else {
            return self.mend_mounts(&entry, owed, servers);
        };
        let open = match standing(core, &sandbox)? {
            Some((AdmissionPhase::Open, admission)) => Some(admission),
            _ => None,
        };
        match (phase, open) {
            (BindingPhase::Closing, _) => {
                let deadline = Instant::now() + AGAIN.0;
                self.finish_close(&entry, &section, deadline)?;
            }
            (BindingPhase::Transferring, Some(admission)) => {
                if let Err(reason) = core.network.await_served(&admission, Instant::now()) {
                    tracing::debug!(%sandbox, %reason, "a committed live update waits for its egress worker");
                    return Ok(false);
                }
                self.stands(&entry, &section)?;
            }
            (BindingPhase::Closed, Some(_)) => {
                self.stands(&entry, &section)?;
            }
            (BindingPhase::Closed, None) => {
                return Ok(owed.is_none());
            }
            _ => {}
        }
        self.mend_mounts(&entry, owed, servers)
    }

    /// Gives the run of `entry` the network it goes on without, where it is `missing`, and has it
    /// forward to its live mounts' servers, where its guest waits for them (`live`): they are
    /// acquired where they are not. An admission that forwards elsewhere is replaced. Answers
    /// what the guest then mounts.
    fn mend_admission(
        &self,
        entry: &SandboxEntry,
        missing: bool,
        live: bool,
    ) -> Result<Option<MountedLive>> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        if binding_of(entry).is_none() {
            return Ok(None);
        }
        let operation = OperationId::new_create();
        let generation = entry.record.execution_generation;
        let servers = live.then(|| {
            core.mounts
                .set_up_live(sandbox, operation, entry.record.tenancy, generation)
        });
        let forwards = match &servers {
            None => Forwards::Unchanged,
            Some(Ok(servers)) => Forwards::To(&servers.forwards),
            // Its network does not wait for a store that does not answer.
            Some(Err(_)) => Forwards::To(&[]),
        };
        let open = match standing(core, &sandbox)? {
            Some((AdmissionPhase::Open, admission)) => Some(admission),
            _ => None,
        };
        let elsewhere = open.as_ref().is_some_and(|open| match &servers {
            Some(Ok(servers)) => servers.forwards != open.forwards,
            _ => false,
        });
        match open {
            Some(admission) if !elsewhere => {
                if missing {
                    core.network.admit(&admission).map_err(|error| {
                        Core::<D>::subsystem("network plane", "state an admission again", error)
                    })?;
                }
            }
            open => {
                let reopened = match open {
                    Some(_) => close_admission(core, &operation, sandbox).map(drop),
                    None => Ok(()),
                };
                reopened
                    .and_then(|()| {
                        reopen_admission_with(core, &operation, entry, generation.0, forwards)
                    })
                    .inspect_err(|error| {
                        core.network_mends.lost(&sandbox, error.to_string());
                    })?;
            }
        }
        core.network_mends.opened(&sandbox);
        if missing {
            tracing::info!(%sandbox, "a run that went on without a network has one again");
        }
        servers
            .transpose()
            .map_err(|error| Core::<D>::subsystem("mount plane", "set up live mounts", error))
    }

    /// The guest of `entry`, where the node holds its VM.
    fn guest_of(&self, entry: &SandboxEntry) -> Option<GuestTarget> {
        let (backend, generation) = self.core.live.filed(&entry.sandbox_id)?;
        self.core.target(entry, backend, generation)
    }

    /// Has the guest of `entry` mount the scratch disks a capture parked, from the drives of its
    /// VM.
    fn mend_scratch(&self, entry: &SandboxEntry) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let Some(target) = self.guest_of(entry) else {
            return Ok(());
        };
        let blocks = core.live.with(&sandbox, |live| {
            crate::entry::capture_mounts::parked_blocks(
                core,
                sandbox,
                &live.vm,
                target.generation.0,
            )
        });
        let blocks = blocks.unwrap_or_default();
        if blocks.is_empty() {
            return Ok(());
        }
        let key = OperationId::new_create().to_string();
        let deadline = Instant::now() + GUEST_BOUND;
        core.guest
            .mount_again(&target, &key, &[], &blocks, deadline)
            .map_err(|error| guest_failure(sandbox, error))?;
        tracing::info!(%sandbox, disks = blocks.len(), "a guest has its scratch disks again");
        Ok(())
    }

    /// Has the guest of `entry` mount the live mounts and the exports it is `owed`, once its
    /// network serves them; whether nothing is left.
    fn mend_mounts(
        &self,
        entry: &SandboxEntry,
        mut owed: OwedMounts,
        servers: Option<MountedLive>,
    ) -> Result<bool> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        if owed.is_none() {
            return Ok(true);
        }
        // A run that names no execution, or no network, has no guest that could ask for them.
        let (Some(target), Some(_)) = (self.guest_of(entry), binding_of(entry)) else {
            return Ok(true);
        };
        let Some((AdmissionPhase::Open, admission)) = standing(core, &sandbox)? else {
            return Ok(false);
        };
        let served = core
            .network
            .await_served(&admission, Instant::now() + AGAIN.0);
        if let Err(reason) = served {
            tracing::debug!(%sandbox, %reason, "a guest's mounts wait for its egress worker");
            return Ok(false);
        }
        let operation = OperationId::new_create();
        let key = operation.to_string();
        let live: &[GuestLiveMount] = servers.as_ref().map_or(&[], |servers| &servers.guest);
        if owed.live && !live.is_empty() {
            core.guest
                .mount_again(&target, &key, live, &[], Instant::now() + GUEST_BOUND)
                .map_err(|error| guest_failure(sandbox, error))?;
            core.mounts.activate(sandbox).map_err(|error| {
                Core::<D>::subsystem("mount plane", "activate live mounts", error)
            })?;
            tracing::info!(%sandbox, mounts = live.len(), "a guest has its live mounts again");
        }
        owed.live = false;
        core.network_mends.left(&sandbox, owed);
        if owed.exports {
            let toolkits = row_toolkits(entry).unwrap_or_default();
            let deadline = Instant::now() + GUEST_BOUND;
            crate::entry::exports::place(core, &target, &toolkits, &key, true, deadline)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
#[path = "network_mend.test.rs"]
mod tests;
