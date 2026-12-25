//! The restore workload: archived resumes whose last step is lost, against the production store's
//! transactions and the production rule of how a pending restore ends.
//!
//! Every sandbox starts as an archive and lives a drawn life on three nodes. A resume assigns a
//! target under a lease and sends it the restore, which arrives at once, late or never. The
//! confirm of a restore that ran is lost in two cases out of five, so the settler finds a pending
//! anchor and asks what became of it. Meanwhile the sandbox is paused, captured, forked, rolled
//! back, resumed and archived again, nodes fall silent and speak again, and nodes start again
//! without their machines. The settler reads, asks and writes at three different moments: anything
//! may happen in between.
//!
//! The store and the settler's rule are the production ones. A node here is a model: what it
//! records of a restore, and what it answers to a status, a fence and a late delivery.
//!
//! What every step checks:
//!
//! - **One owner.** No two nodes hold a run of one sandbox at one tenancy, nor at two tenancies
//!   that were both accepted.
//! - **No run turned back.** An anchor that goes back to its archive because its target says that
//!   nothing runs there has no run and no start under way at that target, and none begins later.
//! - **An end.** Once every fault healed, no restore stays pending, and the owner of a sandbox is
//!   the node that runs it.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_cp_rules::settle::{
    Attempt, Contact, Evidence, SettleAction, Unanswered, is_silent, settle,
};
use agentrun_cp_store::backend::Access;
use agentrun_cp_store::logic::{anchors, archives, nodes};
use agentrun_identity::{ArtifactId, NodeTag, OperationId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::models::{
    ActiveAnchor, ArchiveCommitOutcome, NodeInstanceKey, NodeRecord, NodeRestoreFenceOutcome,
    NodeRestoreState, SandboxAnchor, StoreArchiveCommit, TenantPolicy,
};
use agentrun_scheduling::UnixMs;
use serde_json::{Value, json};

use crate::error::{Result, SimError};
use crate::mobility::{
    START_MS, TENANT, artifact, decode, instance, key_json, node_record, restore_spec, uuid,
};
use crate::rng::SimRng;
use crate::store::SimStore;
use crate::time::SimClock;
use crate::workload::Servers;

/// The name the command line gives the restore workload.
pub const RESTORE_WORKLOAD: &str = "restore-workload";

/// The sandboxes a run of the command line lives where it names none.
pub const RESTORE_SANDBOXES: usize = 4;

/// How long faults and calls go on, in simulated milliseconds.
const LOAD_MS: u64 = 400_000;
/// How long the run settles after them: past the longest silence, the lease and the settler's
/// patience.
const SETTLE_MS: u64 = 240_000;
/// The lease of a resume.
const LEASE_MS: i64 = 60_000;
/// How long a node keeps a refusal: the longest lease it admits.
const REFUSAL_MS: i64 = 900_000;
/// How long a node is silent before its stream counts as stale.
const STALE_MS: i64 = 15_000;
/// The settler's round, its patience with a restore nobody knows, and with a node that is silent.
const ROUND_MS: u64 = 5_000;
const FENCE_AFTER_MS: i64 = 10_000;
const SILENT_AFTER_MS: i64 = 10_000;

/// A defect planted in the model of a node, to prove that a run finds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Planted {
    /// None.
    #[default]
    Nothing,
    /// A run that is being paused, captured, forked, rolled back or resumed is unknown.
    ForgetsBusyRuns,
    /// A restore is on record only once it runs.
    ForgetsStarts,
    /// A fence is answered, and no refusal is kept.
    ForgetsRefusals,
}

/// What a run did, and every invariant it found broken.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct RestoreReport {
    /// The seed.
    pub seed: u64,
    /// Resumes that assigned a target.
    pub resumes: u64,
    /// Restores that ran.
    pub started: u64,
    /// Restores a node refused: they came after a fence, or after their lease.
    pub refused: u64,
    /// Restores that a node took on and that failed.
    pub failed: u64,
    /// Confirms that were lost.
    pub confirms_lost: u64,
    /// Pending restores that the settler confirmed.
    pub settled: u64,
    /// Fences that were asked for.
    pub fences: u64,
    /// Fences and statuses that found the run in the middle of a pause, a capture or the like.
    pub found_busy: u64,
    /// Anchors that went back to their archive because nothing ran.
    pub reverted: u64,
    /// Anchors that went back because their target was lost or silent.
    pub passed_over: u64,
    /// Runs archived again.
    pub archived: u64,
    /// Runs whose anchor had moved on, ended at their node.
    pub discarded: u64,
    /// Silences and restarts of a node.
    pub faults: u64,
    /// The invariants found broken.
    pub violations: Vec<String>,
}

impl RestoreReport {
    /// Whether every invariant held.
    pub fn passed(&self) -> bool {
        self.violations.is_empty()
    }
}

impl std::fmt::Display for RestoreReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(
            f,
            "{RESTORE_WORKLOAD} seed {}: {}",
            self.seed,
            if self.passed() { "passed" } else { "FAILED" }
        )?;
        writeln!(
            f,
            "  {} resumes: {} ran, {} refused, {} failed; {} confirms lost, {} settled",
            self.resumes, self.started, self.refused, self.failed, self.confirms_lost, self.settled
        )?;
        writeln!(
            f,
            "  {} fences, {} runs found busy; {} reverted, {} passed over; {} archived again, {} discarded; {} faults",
            self.fences,
            self.found_busy,
            self.reverted,
            self.passed_over,
            self.archived,
            self.discarded,
            self.faults
        )?;
        for violation in &self.violations {
            writeln!(f, "  violation: {violation}")?;
        }
        Ok(())
    }
}

/// What a run on a node does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Running,
    Paused,
    /// In the middle of a pause, a capture, a fork or a rollback.
    Busy,
    /// A pause that ends.
    Resuming,
    Archiving,
    Ended,
}

#[derive(Clone, Copy, Debug)]
struct Row {
    tenancy: u64,
    state: State,
}

/// A restore a node took on.
#[derive(Clone, Copy, Debug)]
struct Taken {
    tenancy: u64,
    failed: bool,
}

struct Node {
    key: NodeInstanceKey,
    tag: String,
    silent_until: i64,
    silent_since: i64,
    rows: BTreeMap<usize, Row>,
    taken: BTreeMap<usize, Taken>,
    /// The tenancy up to which restores of a sandbox are refused, and until when.
    refusals: BTreeMap<usize, (u64, i64)>,
    /// The runs past their start that its last roster showed.
    roster: BTreeSet<(usize, u64)>,
}

impl Node {
    fn speaks(&self, now: i64) -> bool {
        now >= self.silent_until
    }

    fn refuses(&self, s: usize, tenancy: u64, now: i64) -> bool {
        (self.refusals.get(&s)).is_some_and(|(up_to, until)| *up_to >= tenancy && *until >= now)
    }

    /// What the node says of the restore of `s` at `tenancy`.
    fn judge(&self, s: usize, tenancy: u64, now: i64, planted: Planted) -> NodeRestoreState {
        if let Some(row) = self.rows.get(&s).filter(|row| row.tenancy == tenancy) {
            match row.state {
                State::Busy | State::Resuming if planted == Planted::ForgetsBusyRuns => {
                    return NodeRestoreState::Unknown;
                }
                State::Running | State::Paused | State::Busy | State::Archiving => {
                    return NodeRestoreState::Running;
                }
                State::Resuming => return NodeRestoreState::Restoring,
                State::Ended => return NodeRestoreState::Failed,
            }
        }
        match self.taken.get(&s).filter(|t| t.tenancy == tenancy) {
            Some(_) if planted == Planted::ForgetsStarts => NodeRestoreState::Unknown,
            Some(taken) if taken.failed => NodeRestoreState::Failed,
            Some(_) => NodeRestoreState::Restoring,
            None if self.refuses(s, tenancy, now) => NodeRestoreState::Failed,
            None => NodeRestoreState::Unknown,
        }
    }

    /// Whether a run of `s` at `tenancy` stands here or is about to.
    fn holds(&self, s: usize, tenancy: u64) -> bool {
        let runs = (self.rows.get(&s))
            .is_some_and(|row| row.tenancy == tenancy && row.state != State::Ended);
        let starts =
            (self.taken.get(&s)).is_some_and(|taken| taken.tenancy == tenancy && !taken.failed);
        runs || starts
    }
}

struct Sandbox {
    id: String,
    /// The tenancies the store accepted: it named their owner with nothing pending.
    accepted: BTreeSet<u64>,
    /// The tenancies whose caller was led to the run before its confirm.
    handed_out: BTreeSet<u64>,
    /// The tenancies turned back on the word of their target.
    turned_back: BTreeSet<u64>,
}

/// Who a restore is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Assigned {
    s: usize,
    node: usize,
    incarnation: Uuid,
    tenancy: u64,
    operation: Uuid,
    lease_until: i64,
}

#[derive(Clone, Copy, Debug)]
enum Event {
    /// A caller wants the sandbox.
    Resume(usize),
    /// The restore reaches its target.
    Restore(Assigned),
    /// The target finished the start it took on.
    Started(Assigned),
    /// The API server that sent the restore confirms it.
    Confirm(Assigned),
    /// Its caller does something with the run.
    Verb(Assigned),
    /// That is done.
    VerbDone(Assigned, State),
    /// The node's frames: its roster, and the runs it must end.
    Beat(usize),
    /// The settler's round.
    Round,
    /// The settler writes what it decided.
    Decide(Assigned, SettleAction),
    /// A node falls silent, or starts again without its machines.
    Fault,
}

struct Run {
    store: SimStore,
    clock: SimClock,
    rng: SimRng,
    nodes: Vec<Node>,
    sandboxes: Vec<Sandbox>,
    events: BTreeMap<(u64, u64), Event>,
    /// The questions each target left unanswered in a row, and since when.
    unanswered: BTreeMap<Uuid, (u32, i64)>,
    planted: Planted,
    next: u128,
    order: u64,
    load_end: u64,
    report: RestoreReport,
}

fn config(error: impl std::fmt::Display) -> SimError {
    SimError::Config {
        reason: error.to_string(),
        location: snafu::location!(),
    }
}

/// The restore an anchor waits for; `None` where nothing is pending.
fn pending_of(s: usize, a: &ActiveAnchor, nodes: &[Node]) -> Option<Assigned> {
    let pending = a.pending.as_ref()?;
    Some(Assigned {
        s,
        node: nodes
            .iter()
            .position(|n| n.key.node_id == a.owner.node_id)?,
        incarnation: a.owner.instance_uid,
        tenancy: a.tenancy.parse().ok()?,
        operation: pending.operation_id,
        lease_until: pending.lease_until,
    })
}

impl Run {
    fn now(&self) -> i64 {
        self.clock.now_i64()
    }

    fn fresh(&mut self) -> Uuid {
        self.next += 1;
        uuid(self.next)
    }

    fn after(&mut self, ms: u64, event: Event) {
        self.order += 1;
        let at = self.clock.now().0 + ms;
        self.events.insert((at, self.order), event);
    }

    fn is_loading(&self) -> bool {
        self.clock.now().0 < self.load_end
    }

    fn violate(&mut self, s: usize, what: String) {
        let at = self.clock.now().0 - START_MS;
        let id = &self.sandboxes[s].id;
        self.report
            .violations
            .push(format!("{at} ms, {id}: {what}"));
    }

    fn anchor(&self, s: usize) -> Option<SandboxAnchor> {
        self.store.anchor_direct(&self.sandboxes[s].id)
    }

    fn put(&mut self, s: usize, command: Value) -> Result<bool> {
        let command = decode(command)?;
        let id = self.sandboxes[s].id.clone();
        let written = self
            .store
            .direct(Access::Write, &|tx| anchors::put(tx, &id, &command));
        self.accept(s);
        Ok(written.is_ok())
    }

    /// Notes the tenancy of an owner with nothing pending.
    fn accept(&mut self, s: usize) {
        if let Some(SandboxAnchor::ActiveAnchor(a)) = self.anchor(s)
            && a.pending.is_none()
            && let Ok(tenancy) = a.tenancy.parse()
        {
            self.sandboxes[s].accepted.insert(tenancy);
        }
    }

    fn assigned(command: &str, a: &Assigned, key: &NodeInstanceKey) -> Value {
        json!({
            "command": command,
            "owner": {"node_id": key.node_id, "instance_uid": a.incarnation.to_string()},
            "tenancy": a.tenancy.to_string(),
            "operation_id": a.operation.to_string()
        })
    }

    /// Commits an archive of the run of `s` at `tenancy` that `owner` holds.
    fn archive(&mut self, s: usize, owner: usize, tenancy: u64) -> Result<bool> {
        let id = self.sandboxes[s].id.clone();
        let sid = SandboxId::parse(&id).map_err(config)?;
        let (pause, attempt) = (self.fresh(), self.fresh());
        let artifact_id = ArtifactId::archive(sid, tenancy, OperationId::from_uuid(pause));
        let commit: StoreArchiveCommit = decode(json!({
            "caller": key_json(&self.nodes[owner].key),
            "commit": {
                "sandbox_id": id,
                "operation_id": null,
                "tenancy": tenancy.to_string(),
                "archive_attempt_id": attempt.to_string(),
                "commit_not_after": self.now() + 3_600_000,
                "artifact": artifact(&artifact_id.to_string(), pause, &format!("{id}-{tenancy}-{pause}"))?,
                "resume_mode": "memory_restore",
                "restore_spec": restore_spec(),
                "expires_at": self.now() + 86_400_000
            }
        }))?;
        let written = self
            .store
            .direct(Access::Write, &|tx| archives::commit(tx, &commit));
        Ok(matches!(written, Ok(ArchiveCommitOutcome::Committed)))
    }

    /// A caller asks for its sandbox: an archive is given to a node.
    fn resume(&mut self, s: usize) -> Result<()> {
        if self.is_loading() {
            let wait = 1_000 + self.rng.below(40_000);
            self.after(wait, Event::Resume(s));
        }
        let Some(SandboxAnchor::ArchivedAnchor(archive)) = self.anchor(s) else {
            return Ok(());
        };
        let node = usize::try_from(self.rng.below(3)).unwrap_or(0);
        let operation = self.fresh();
        let lease_until = self.now() + LEASE_MS;
        let command = json!({
            "command": "resume",
            "expect_artifact_id": archive.artifact_id,
            "expect_tenancy": archive.tenancy,
            "target": key_json(&self.nodes[node].key),
            "operation_id": operation.to_string(),
            "lease_until": lease_until
        });
        if !self.put(s, command)? {
            return Ok(());
        }
        self.report.resumes += 1;
        let Some(SandboxAnchor::ActiveAnchor(active)) = self.anchor(s) else {
            return Ok(());
        };
        let Some(assigned) = pending_of(s, &active, &self.nodes) else {
            self.violate(s, "a resume left nothing pending".to_owned());
            return Ok(());
        };
        // At once, late, or never.
        let delay = match self.rng.below(10) {
            0..=6 => 1 + self.rng.below(100),
            7 | 8 => self.rng.below(90_000),
            _ => return Ok(()),
        };
        self.after(delay, Event::Restore(assigned));
        Ok(())
    }

    /// The node `a` names, where it is still that incarnation.
    fn target(&mut self, a: &Assigned) -> Option<&mut Node> {
        let node = &mut self.nodes[a.node];
        (node.key.instance_uid == a.incarnation).then_some(node)
    }

    fn restore(&mut self, a: Assigned) {
        let now = self.now();
        let forgets = self.planted == Planted::ForgetsRefusals;
        let Some(node) = self.target(&a).filter(|node| node.speaks(now)) else {
            return;
        };
        // One restore of a sandbox runs at a time: a second one waits the first out within its own
        // lease, and is judged only then.
        let starts = (node.taken.get(&a.s)).is_some_and(|taken| !taken.failed);
        if starts && now < a.lease_until {
            self.after(500, Event::Restore(a));
            return;
        }
        let newest = (node.rows.get(&a.s).map(|row| row.tenancy))
            .max(node.taken.get(&a.s).map(|taken| taken.tenancy));
        let stands = (node.rows.get(&a.s)).is_some_and(|row| row.state != State::Ended);
        let is_refused = node.refuses(a.s, a.tenancy, now) && !forgets;
        if newest.is_some_and(|newest| newest >= a.tenancy) {
            return;
        }
        let failed = stands || is_refused || now >= a.lease_until;
        let taken = Taken {
            tenancy: a.tenancy,
            failed,
        };
        node.taken.insert(a.s, taken);
        if failed {
            self.report.refused += 1;
            return;
        }
        let start = 50 + self.rng.below(45_000);
        self.after(start, Event::Started(a));
    }

    fn started(&mut self, a: Assigned) {
        let fails = self.rng.chance(150_000);
        let Some(node) = self.target(&a) else {
            return;
        };
        if fails {
            if let Some(taken) = node.taken.get_mut(&a.s) {
                taken.failed = true;
            }
            self.report.failed += 1;
            return;
        }
        node.taken.remove(&a.s);
        let row = Row {
            tenancy: a.tenancy,
            state: State::Running,
        };
        node.rows.insert(a.s, row);
        self.report.started += 1;
        if self.sandboxes[a.s].turned_back.contains(&a.tenancy) {
            self.violate(
                a.s,
                format!(
                    "a run began at tenancy {} after its anchor was turned back",
                    a.tenancy
                ),
            );
        }
        // The API server that sent it hears of it, or is gone.
        if self.rng.chance(400_000) {
            self.report.confirms_lost += 1;
        } else {
            let delay = 1 + self.rng.below(20_000);
            self.after(delay, Event::Confirm(a));
        }
        if self.rng.chance(250_000) {
            self.sandboxes[a.s].handed_out.insert(a.tenancy);
        }
        let wait = self.rng.below(20_000);
        self.after(wait, Event::Verb(a));
    }

    fn confirm(&mut self, a: Assigned) -> Result<()> {
        let command = Self::assigned("confirm", &a, &self.nodes[a.node].key);
        self.put(a.s, command)?;
        Ok(())
    }

    fn verb(&mut self, a: Assigned) {
        let draw = self.rng.below(100);
        let now = self.now();
        let loading = self.is_loading();
        let Some(row) = self
            .target(&a)
            .filter(|node| node.speaks(now))
            .and_then(|node| node.rows.get_mut(&a.s))
            .filter(|row| row.tenancy == a.tenancy)
        else {
            if loading {
                self.after(10_000, Event::Verb(a));
            }
            return;
        };
        let (during, end) = match (row.state, draw) {
            (State::Paused, _) => (State::Resuming, State::Running),
            // A pause, or a capture, a fork or a rollback.
            (State::Running, 0..=44) => (State::Busy, State::Paused),
            (State::Running, 45..=84) => (State::Busy, State::Running),
            (State::Running, _) => (State::Archiving, State::Ended),
            _ => return,
        };
        row.state = during;
        let length = 100 + self.rng.below(30_000);
        self.after(length, Event::VerbDone(a, end));
    }

    fn verb_done(&mut self, a: Assigned, end: State) -> Result<()> {
        let is_there = |node: &&mut Node| {
            let row = node.rows.get(&a.s);
            row.is_some_and(|row| row.tenancy == a.tenancy && row.state != State::Ended)
        };
        if self.target(&a).filter(is_there).is_none() {
            return Ok(());
        }
        let mut end = end;
        if end == State::Ended {
            // A node that is cut off cannot commit; neither can one whose anchor moved on.
            let now = self.now();
            let is_sent = self.nodes[a.node].speaks(now);
            if is_sent && self.archive(a.s, a.node, a.tenancy)? {
                self.report.archived += 1;
            } else {
                end = State::Running;
            }
        }
        if let Some(row) = self.nodes[a.node].rows.get_mut(&a.s) {
            row.state = end;
        }
        if end != State::Ended && self.is_loading() {
            let wait = self.rng.below(20_000);
            self.after(wait, Event::Verb(a));
        }
        Ok(())
    }

    /// The node's frames: its roster, and the end of each run whose anchor moved on.
    fn beat(&mut self, n: usize) {
        let beats_in = 1_000 + self.rng.below(4_000);
        self.after(beats_in, Event::Beat(n));
        let now = self.now();
        if !self.nodes[n].speaks(now) {
            return;
        }
        let obsolete: Vec<usize> = (self.nodes[n].rows.iter())
            .filter(|(_, row)| row.state != State::Ended)
            .filter(|(s, row)| match self.anchor(**s) {
                Some(SandboxAnchor::ActiveAnchor(a)) => {
                    let tenancy = a.tenancy.parse().unwrap_or(0);
                    tenancy > row.tenancy
                        || (tenancy == row.tenancy && a.owner != self.nodes[n].key)
                }
                Some(SandboxAnchor::ArchivedAnchor(a)) => {
                    a.tenancy.parse().unwrap_or(0) >= row.tenancy && row.state != State::Archiving
                }
                _ => false,
            })
            .map(|(s, _)| *s)
            .collect();
        for s in obsolete {
            if let Some(row) = self.nodes[n].rows.get_mut(&s) {
                row.state = State::Ended;
                self.report.discarded += 1;
            }
        }
        let node = &mut self.nodes[n];
        node.roster = (node.rows.iter())
            .filter(|(_, row)| !matches!(row.state, State::Ended | State::Resuming))
            .map(|(s, row)| (*s, row.tenancy))
            .collect();
    }

    /// What the settler learns of the target of `a`.
    fn evidence(&mut self, a: &Assigned) -> Evidence {
        let now = self.now();
        let planted = self.planted;
        if self.nodes[a.node].key.instance_uid != a.incarnation {
            return Evidence::Withdrawn;
        }
        let call_fails = self.rng.chance(100_000);
        let node = &self.nodes[a.node];
        if node.roster.contains(&(a.s, a.tenancy)) {
            return Evidence::Shown;
        }
        if node.speaks(now) && !call_fails {
            self.unanswered.remove(&a.incarnation);
            let is_busy = (node.rows.get(&a.s))
                .is_some_and(|row| matches!(row.state, State::Busy | State::Resuming));
            let state = node.judge(a.s, a.tenancy, now, planted);
            self.report.found_busy += u64::from(is_busy);
            return Evidence::Status(state);
        }
        let contact = match node.speaks(now) {
            true => Contact::Live,
            false if now - node.silent_since >= STALE_MS => Contact::Stale,
            false => Contact::Live,
        };
        let missed = self.unanswered.entry(a.incarnation).or_insert((0, now));
        missed.0 += 1;
        let unanswered = Unanswered {
            count: missed.0,
            for_ms: now - missed.1,
        };
        match is_silent(contact, unanswered, SILENT_AFTER_MS) {
            true => Evidence::Silent,
            false => Evidence::Unclear,
        }
    }

    fn fence(&mut self, a: &Assigned) -> Evidence {
        let now = self.now();
        let planted = self.planted;
        if self.nodes[a.node].key.instance_uid != a.incarnation || !self.nodes[a.node].speaks(now) {
            return Evidence::Unclear;
        }
        self.report.fences += 1;
        let node = &mut self.nodes[a.node];
        let outcome = match node.judge(a.s, a.tenancy, now, planted) {
            NodeRestoreState::Running => NodeRestoreFenceOutcome::Running,
            NodeRestoreState::Restoring => NodeRestoreFenceOutcome::Restoring,
            NodeRestoreState::Failed => NodeRestoreFenceOutcome::Failed,
            NodeRestoreState::Unknown => {
                node.refusals.insert(a.s, (a.tenancy, now + REFUSAL_MS));
                NodeRestoreFenceOutcome::Fenced
            }
        };
        Evidence::Fenced(outcome)
    }

    fn round(&mut self) -> Result<()> {
        self.after(ROUND_MS, Event::Round);
        let now = self.now();
        let page = self
            .store
            .direct(Access::Read, &|tx| anchors::pending(tx, None, 256))
            .map_err(config)?;
        for anchor in page.anchors {
            let SandboxAnchor::ActiveAnchor(active) = anchor else {
                continue;
            };
            let s = (self.sandboxes.iter()).position(|s| s.id == active.sandbox_id);
            let Some(a) = s.and_then(|s| pending_of(s, &active, &self.nodes)) else {
                continue;
            };
            let age_ms = active.pending.as_ref().map_or(0, |p| now - p.assigned_at);
            if age_ms < FENCE_AFTER_MS {
                continue;
            }
            let attempt = Attempt {
                age_ms,
                lease_over: now >= a.lease_until,
                of_migration: false,
                answered: self.sandboxes[a.s].handed_out.contains(&a.tenancy),
            };
            let evidence = self.evidence(&a);
            let mut action = settle(evidence, attempt, FENCE_AFTER_MS);
            if action == SettleAction::Fence {
                action = settle(self.fence(&a), attempt, FENCE_AFTER_MS);
            }
            if action != SettleAction::Wait {
                let delay = self.rng.below(3_000);
                self.after(delay, Event::Decide(a, action));
            }
        }
        Ok(())
    }

    fn decide(&mut self, a: Assigned, action: SettleAction) -> Result<()> {
        let command = match action {
            SettleAction::Confirm => "confirm",
            _ => "revert",
        };
        let command = Self::assigned(command, &a, &self.nodes[a.node].key);
        if !self.put(a.s, command)? {
            return Ok(());
        }
        match action {
            SettleAction::Confirm => self.report.settled += 1,
            SettleAction::PassOver => self.report.passed_over += 1,
            _ => {
                self.report.reverted += 1;
                self.sandboxes[a.s].turned_back.insert(a.tenancy);
                if self.target(&a).is_some_and(|n| n.holds(a.s, a.tenancy)) {
                    self.violate(
                        a.s,
                        format!(
                            "the anchor was turned back while its target holds the run of tenancy {}",
                            a.tenancy
                        ),
                    );
                }
            }
        }
        Ok(())
    }

    fn fault(&mut self) -> Result<()> {
        if !self.is_loading() {
            return Ok(());
        }
        let wait = 10_000 + self.rng.below(50_000);
        self.after(wait, Event::Fault);
        self.report.faults += 1;
        let now = self.now();
        let n = usize::try_from(self.rng.below(3)).unwrap_or(0);
        if !self.rng.chance(300_000) {
            let length = i64::try_from(5_000 + self.rng.below(90_000)).unwrap_or(0);
            let node = &mut self.nodes[n];
            if node.speaks(now) {
                node.silent_since = now;
            }
            node.silent_until = node.silent_until.max(now + length);
            return Ok(());
        }
        // The host starts again: its machines are gone, and so is what it knew of them.
        self.next += 1;
        let node = &mut self.nodes[n];
        node.key.instance_uid = instance(self.next);
        node.rows.clear();
        node.taken.clear();
        node.refusals.clear();
        node.roster.clear();
        node.silent_until = now;
        self.register(n)
    }

    fn register(&mut self, n: usize) -> Result<()> {
        let node = &self.nodes[n];
        let record: NodeRecord = decode(node_record(&node.key, &node.tag))?;
        self.store
            .direct(Access::Write, &|tx| nodes::register(tx, &record))
            .map_err(config)?;
        Ok(())
    }

    /// No two nodes hold a run of `s` at one tenancy, nor at two accepted ones.
    fn check_owners(&mut self, s: usize) {
        let runs: Vec<(usize, u64)> = (self.nodes.iter().enumerate())
            .filter_map(|(n, node)| Some((n, *node.rows.get(&s)?)))
            .filter(|(_, row)| row.state != State::Ended)
            .map(|(n, row)| (n, row.tenancy))
            .collect();
        let accepted = &self.sandboxes[s].accepted;
        let owners: Vec<_> = (runs.iter())
            .filter(|(_, tenancy)| accepted.contains(tenancy))
            .collect();
        let tenancies: BTreeSet<u64> = runs.iter().map(|(_, tenancy)| *tenancy).collect();
        if owners.len() > 1 || tenancies.len() < runs.len() {
            self.violate(s, format!("two nodes hold a run (node, tenancy): {runs:?}"));
        }
    }

    /// Every fault healed long ago.
    fn check_end(&mut self) {
        for s in 0..self.sandboxes.len() {
            match self.anchor(s) {
                Some(SandboxAnchor::ActiveAnchor(a)) => {
                    if a.pending.is_some() {
                        self.violate(s, format!("a restore is still pending: {a:?}"));
                        continue;
                    }
                    // A host that started again took the machines of its runs with it.
                    let Some(node) = self.nodes.iter().find(|n| n.key == a.owner) else {
                        continue;
                    };
                    let tenancy = a.tenancy.parse().unwrap_or(0);
                    if !node.holds(s, tenancy) {
                        self.violate(
                            s,
                            format!(
                                "its owner {} holds no run of tenancy {tenancy}",
                                a.owner.node_id
                            ),
                        );
                    }
                }
                Some(SandboxAnchor::ArchivedAnchor(_)) => {}
                other => self.violate(s, format!("its anchor is {other:?}")),
            }
        }
    }

    fn handle(&mut self, event: Event) -> Result<Option<usize>> {
        Ok(match event {
            Event::Resume(s) => {
                self.resume(s)?;
                None
            }
            Event::Restore(a) => {
                self.restore(a);
                None
            }
            Event::Started(a) => {
                self.started(a);
                Some(a.s)
            }
            Event::Confirm(a) => {
                self.confirm(a)?;
                Some(a.s)
            }
            Event::Verb(a) => {
                self.verb(a);
                None
            }
            Event::VerbDone(a, end) => {
                self.verb_done(a, end)?;
                Some(a.s)
            }
            Event::Beat(n) => {
                self.beat(n);
                None
            }
            Event::Round => {
                self.round()?;
                None
            }
            Event::Decide(a, action) => {
                self.decide(a, action)?;
                Some(a.s)
            }
            Event::Fault => {
                self.fault()?;
                None
            }
        })
    }
}

/// Runs the restore workload of `sandboxes` sandboxes under `seed`, its store on the one of
/// `servers`.
pub fn run(seed: u64, sandboxes: usize, servers: &Servers) -> Result<RestoreReport> {
    run_with(seed, sandboxes, servers, Planted::Nothing)
}

/// [`run`], with a defect planted in the nodes.
pub(crate) fn run_with(
    seed: u64,
    sandboxes: usize,
    servers: &Servers,
    planted: Planted,
) -> Result<RestoreReport> {
    let clock = SimClock::new();
    clock.advance_to(UnixMs(START_MS));
    let mut rng = SimRng::new(seed);
    let store = servers.store(&clock, rng.fork(1))?;
    let tenant = TenantId::parse(TENANT).map_err(config)?;
    store.register_tenant("tenant-restore", tenant)?;
    let policy: TenantPolicy = decode(json!({
        "tenant_id": TENANT, "auth_epoch": 1, "revoked": false,
        "quota_mode": "off", "quota_limit": 0, "quota_margin": 0,
        "redis_degrade": "local_rate_limit", "local_bucket_capacity": 2,
        "local_refill_per_second": 0.5, "archive_target": "object_storage",
        "archive_after_secs": 0, "artifact_sharing": "none", "fork_max": 16,
        "sandbox_vcpus_max": 64, "sandbox_mem_mib_max": 262_144,
        "default_class": "best_effort", "max_class": "latency_sensitive",
        "remote_memory": [], "rootfs": [], "virt": "any", "replica_period_secs": 0,
        "updated_at": 0
    }))?;
    store.put_policy(&policy)?;
    let nodes = (["tagaaaaa", "tagbbbbb", "tagccccc"].iter().zip(1u128..))
        .map(|(tag, n)| Node {
            key: NodeInstanceKey {
                node_id: format!("node-{n}"),
                instance_uid: instance(n),
            },
            tag: (*tag).to_owned(),
            silent_until: 0,
            silent_since: 0,
            rows: BTreeMap::new(),
            taken: BTreeMap::new(),
            refusals: BTreeMap::new(),
            roster: BTreeSet::new(),
        })
        .collect();
    let mut run = Run {
        store,
        clock,
        rng,
        nodes,
        sandboxes: Vec::new(),
        events: BTreeMap::new(),
        unanswered: BTreeMap::new(),
        planted,
        next: 16,
        order: 0,
        load_end: START_MS + LOAD_MS,
        report: RestoreReport {
            seed,
            ..RestoreReport::default()
        },
    };
    for n in 0..run.nodes.len() {
        run.register(n)?;
        run.after(1 + n as u64, Event::Beat(n));
    }
    for s in 0..sandboxes {
        let source = s % run.nodes.len();
        let tag = NodeTag::parse(&run.nodes[source].tag).map_err(config)?;
        let id = SandboxId::from_uuid(tenant, run.fresh(), tag).to_string();
        run.sandboxes.push(Sandbox {
            id,
            accepted: BTreeSet::new(),
            handed_out: BTreeSet::new(),
            turned_back: BTreeSet::new(),
        });
        if !run.archive(s, source, 0)? {
            return Err(config("a first archive was refused"));
        }
        let wait = run.rng.below(20_000);
        run.after(wait, Event::Resume(s));
    }
    run.after(ROUND_MS, Event::Round);
    let wait = run.rng.below(40_000);
    run.after(wait, Event::Fault);
    let end = run.load_end + SETTLE_MS;
    while let Some(((at, _), event)) = run.events.pop_first() {
        if at > end {
            break;
        }
        run.clock.advance_to(UnixMs(at));
        if let Some(s) = run.handle(event)? {
            run.check_owners(s);
        }
        if !run.report.violations.is_empty() {
            // What follows a broken invariant proves nothing more.
            return Ok(run.report);
        }
    }
    run.check_end();
    Ok(run.report)
}

#[cfg(test)]
#[path = "restore.test.rs"]
mod tests;
