#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Every order of events of one sandbox's life. The store's transitions and the rules by which a
//! server resumes, settles, kills and judges a run are the ones that serve; the nodes, the network
//! and the servers' loops are small models of theirs. From a first state every step that anybody
//! can take is taken, and with each call a few go wrong: the answer is lost, or the call arrives at
//! any later time. In every state what a tenant was told has to be true, and from
//! every state the sandbox has to come to one end: one run, one archive or one tombstone.
//!
//! Time is not modelled: whatever may be waited for may be over. One or two things go wrong in a
//! case. Where two servers or a kill are at work, the settler waits for the servers and two nodes
//! can be used, which keeps the states to those that a test can go through. A move is its commit and
//! what follows it: the rounds before its stop, and the room at its target, are not here. Nor is a
//! fork.

mod support;

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fmt;
use std::hash::{DefaultHasher, Hasher};
use std::sync::{Arc, LazyLock};

use agentrun_cp_rules::handoff::{Handoff, Source, Turn};
use agentrun_cp_rules::kill::{
    Assignment, EndStep, Ended, FenceStep, KillStep, on_anchor, on_fence, on_report,
};
use agentrun_cp_rules::runs::{Run, Verdict, judge};
use agentrun_cp_rules::settle::{Attempt, Evidence, SettleAction, settle};
use agentrun_cp_store::anchor::{self, Command, Context, Decision, Refused, tenancy_of};
use agentrun_identity::Uuid;
use agentrun_internal_api::models::{
    AnchorExpectation, DeletedReason, HandoffAttempt, NodeInstanceKey, NodeRestoreFenceOutcome,
    NodeRestoreState, ResumeMode, SandboxAnchor, SandboxRestoreSpec,
};

const NODES: usize = 3;
/// The node that the sandbox was created on.
const BIRTH: usize = 0;
/// How many targets one resume tries.
const TARGETS: usize = 3;
/// More states than this take more memory than a test should.
const MOST: usize = 1_000_000;
/// How often a caller whose kill failed sends it again.
const REPEATS: u8 = 1;
/// How many nodes a move gives its sandbox to, its source among them.
const MOVE_ATTEMPTS: u64 = 3;
/// The operation of a move, which its restores are numbered under.
const MOVE: u128 = 9;

/// A rule that somebody forgot. A model that finds nothing proves nothing: each has to be found.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Forgotten {
    Nothing,
    /// An attempt that its target does not know goes back to the archive with no fence.
    TheFence,
    /// A kill that ended a run is done, whatever its node says of a commit.
    TheTombstone,
    /// The archive goes when a restore is assigned, and not when it runs.
    ToKeepTheArchive,
    /// A target gets its restore before the anchor names it.
    TheAnchorFirst,
    /// The source of a move runs its guest again once its commit was refused, and does not ask the
    /// store for the commit's end.
    TheAbandon,
    /// The store lets a resume take the archive of a move that goes on.
    TheMove,
}

fn key(node: usize) -> NodeInstanceKey {
    NodeInstanceKey {
        node_id: format!("n{node}"),
        instance_uid: uuid(node as u128 + 1),
    }
}

fn index(key: &NodeInstanceKey) -> usize {
    key.node_id[1..].parse().unwrap()
}

fn uuid(n: u128) -> Uuid {
    Uuid::from_bytes(n.to_be_bytes())
}

fn restore_spec() -> SandboxRestoreSpec {
    static SPEC: LazyLock<SandboxRestoreSpec> =
        LazyLock::new(|| serde_json::from_value(support::restore_spec()).unwrap());
    SPEC.clone()
}

/// The anchor, whose debug text is what tells one from another.
#[derive(Clone)]
struct Held(Option<Arc<SandboxAnchor>>);

impl Held {
    fn get(&self) -> Option<&SandboxAnchor> {
        self.0.as_deref()
    }
}

impl fmt::Debug for Held {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.get() {
            None => write!(f, "none"),
            Some(SandboxAnchor::ActiveAnchor(a)) => {
                write!(f, "active {} at {}", a.tenancy, a.owner.node_id)?;
                if let Some(p) = &a.pending {
                    write!(f, " pending {} of {}", p.operation_id, p.artifact_id)?;
                }
                match &a.replica {
                    Some(replica) => write!(f, " replica {}", replica.artifact_id),
                    None => Ok(()),
                }
            }
            Some(SandboxAnchor::ArchivedAnchor(a)) => {
                let reverted = a.reverted_owner.as_ref().map(|owner| &owner.node_id);
                write!(f, "archived {} {}", a.tenancy, a.artifact_id)?;
                write!(f, " of {} reverted {reverted:?}", a.source.node_id)
            }
            Some(SandboxAnchor::DeletedAnchor(a)) => {
                write!(f, "deleted {} by {:?}", a.tenancy, a.operation_id)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Restoring,
    Runs,
    /// Paused, and its node commits the archive. The commit may land once it was sent.
    Archives {
        sent: bool,
    },
    /// Its machine is held for a move whose commit is undecided.
    Moves {
        sent: bool,
        /// The commit was refused, or took too long: the store is asked to abandon it.
        given_up: bool,
    },
    Ended {
        by: Option<u128>,
        commit_may_land: bool,
        /// Whether the node still has to tell the cell of the end.
        owed: bool,
    },
    /// The sandbox left the node: archived, or taken from it.
    Left,
}

#[derive(Clone, Copy, Debug)]
struct Row {
    tenancy: i64,
    state: State,
}

#[derive(Clone, Copy, Debug)]
struct Node {
    row: Option<Row>,
    /// The last restore that the node took on or refused, and whether it failed.
    attempt: Option<(i64, bool)>,
    /// Restores at this tenancy and below are refused.
    refuses: i64,
    /// Nobody reaches it, and it reaches nobody.
    cut: bool,
    /// The registry withdrew it. Its machine may be there all the same.
    withdrawn: bool,
}

impl Node {
    fn live(&self) -> Option<i64> {
        let row = self.row?;
        let live = !matches!(row.state, State::Ended { .. } | State::Left);
        live.then_some(row.tenancy)
    }

    /// What it knows of the restore at `tenancy`.
    fn status(&self, tenancy: i64) -> NodeRestoreState {
        match self.row.filter(|row| row.tenancy == tenancy) {
            Some(row) => match row.state {
                State::Runs | State::Archives { .. } | State::Moves { .. } => {
                    NodeRestoreState::Running
                }
                State::Restoring => NodeRestoreState::Restoring,
                State::Ended { .. } | State::Left => NodeRestoreState::Failed,
            },
            None => match self.attempt.filter(|(of, _)| *of == tenancy) {
                Some((_, false)) => NodeRestoreState::Restoring,
                Some((_, true)) => NodeRestoreState::Failed,
                None if self.refuses >= tenancy => NodeRestoreState::Failed,
                None => NodeRestoreState::Unknown,
            },
        }
    }

    fn restore(&mut self, tenancy: i64) {
        let newest = self
            .row
            .map(|row| row.tenancy)
            .max(self.attempt.map(|a| a.0));
        if newest.is_some_and(|newest| newest >= tenancy) {
            // A later one, or this very one again: what stands answers.
            return;
        }
        if self.live().is_some() || self.refuses >= tenancy {
            self.attempt = Some((tenancy, true));
            return;
        }
        self.attempt = Some((tenancy, false));
        self.row = Some(Row {
            tenancy,
            state: State::Restoring,
        });
    }

    fn fence(&mut self, tenancy: i64) -> NodeRestoreFenceOutcome {
        let outcome = match self.status(tenancy) {
            NodeRestoreState::Running => return NodeRestoreFenceOutcome::Running,
            NodeRestoreState::Restoring => return NodeRestoreFenceOutcome::Restoring,
            NodeRestoreState::Failed => NodeRestoreFenceOutcome::Failed,
            NodeRestoreState::Unknown => NodeRestoreFenceOutcome::Fenced,
        };
        self.refuses = self.refuses.max(tenancy);
        outcome
    }

    /// Ends the run, for the kill `by` or for good reasons of its own. None where there is none.
    fn end(&mut self, by: Option<u128>) -> Option<(i64, bool)> {
        let row = self.row.as_mut()?;
        let commit_may_land = match row.state {
            State::Left => return None,
            State::Ended {
                commit_may_land, ..
            } => return Some((row.tenancy, commit_may_land)),
            State::Archives { sent } | State::Moves { sent, .. } => sent,
            State::Restoring | State::Runs => false,
        };
        if row.state == State::Restoring {
            self.attempt = Some((row.tenancy, true));
        }
        row.state = State::Ended {
            by,
            commit_may_land,
            owed: row.tenancy > 0 || commit_may_land,
        };
        Some((row.tenancy, commit_may_land))
    }
}

/// A command to the store.
#[derive(Clone, Debug)]
enum Put {
    Archive {
        node: usize,
        tenancy: i64,
    },
    Resume {
        target: usize,
        artifact: String,
        tenancy: i64,
        op: u128,
        lost: Option<usize>,
    },
    Revert {
        node: usize,
        tenancy: i64,
        op: u128,
        /// The target is lost to whoever takes the assignment back, and may run all the same.
        lost: bool,
    },
    Confirm {
        node: usize,
        tenancy: i64,
        op: u128,
    },
    Delete {
        expect: AnchorExpectation,
        op: Option<u128>,
    },
    /// The commit of a move: the archive and its first target in one.
    Move {
        target: usize,
    },
    Abandon,
    /// The next target of a move.
    Assign {
        target: usize,
        tenancy: i64,
        op: u128,
        source_closed: bool,
    },
    ConfirmMove {
        node: usize,
        tenancy: i64,
        op: u128,
    },
    GiveUpMove,
}

/// The open move of a sandbox, as the store keeps it.
#[derive(Clone, Debug)]
struct Move {
    attempts: Vec<HandoffAttempt>,
    /// Its window is spent.
    is_late: bool,
}

/// The rules of a move, over what one of its drivers knows.
fn rule_of<'a>(
    source: &'a NodeInstanceKey,
    attempts: &'a [HandoffAttempt],
    is_late: bool,
) -> Handoff<'a> {
    Handoff {
        source,
        attempts,
        retry_attempts: MOVE_ATTEMPTS,
        retry_until_ms: if is_late { 0 } else { 2 },
    }
}

fn attempt_of(target: usize, tenancy: i64, op: u128) -> HandoffAttempt {
    HandoffAttempt {
        owner: key(target),
        tenancy: tenancy.to_string(),
        operation_id: uuid(op),
        lease_until: 2,
    }
}

/// A call over the network.
#[derive(Clone, Debug)]
enum Call {
    Store(Put),
    Restore { node: usize, tenancy: i64 },
    Fence { node: usize, tenancy: i64 },
    Kill { node: usize, op: u128 },
}

impl Call {
    fn node(&self) -> Option<usize> {
        match self {
            Call::Store(_) => None,
            Call::Restore { node, .. } | Call::Fence { node, .. } | Call::Kill { node, .. } => {
                Some(*node)
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Answer {
    Written(Result<(), Refused>),
    Taken,
    Fenced(NodeRestoreFenceOutcome),
    /// The run that ended there: its tenancy, and whether a commit of it may land. None where the
    /// node does not hold the sandbox.
    Killed(Option<(i64, bool)>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    /// The resume of one server.
    Resumes,
    /// The settling of the admin worker, which starts nothing.
    Settles,
    /// The drive of a committed move, by whichever server is asked to advance it.
    Moves,
}

#[derive(Clone, Debug)]
struct Drive {
    request: u128,
    role: Role,
    /// The owner whose host is gone, where its replica is restored.
    lost: Option<usize>,
    seen: Option<Held>,
    word: Option<Evidence>,
    writing: Option<Put>,
    send: Option<(usize, i64)>,
    own: BTreeSet<i64>,
    tried: BTreeSet<usize>,
    /// The attempts of the move, as it was read.
    attempts: Vec<HandoffAttempt>,
    /// The restore of the last of them was sent by this drive.
    sent: bool,
    over: Option<&'static str>,
}

impl Drive {
    fn new(request: u128) -> Self {
        Drive {
            request,
            role: Role::Resumes,
            lost: None,
            seen: None,
            word: None,
            writing: None,
            send: None,
            own: BTreeSet::new(),
            tried: BTreeSet::new(),
            attempts: Vec::new(),
            sent: false,
            over: None,
        }
    }

    fn settler() -> Self {
        Drive {
            role: Role::Settles,
            ..Drive::new(0)
        }
    }

    fn mover() -> Self {
        Drive {
            role: Role::Moves,
            ..Drive::new(MOVE)
        }
    }

    /// It is through, and what it knew is nobody's.
    fn end(&mut self, why: &'static str) {
        *self = Drive {
            over: Some(why),
            ..Drive::new(self.request)
        };
    }
}

#[derive(Clone, Debug)]
enum At {
    Start,
    Ask(usize),
    Look,
    /// The anchor names this owner.
    End(usize, AnchorExpectation),
    Fence(Assignment),
    /// The fence found a run.
    Fenced(Assignment),
    Write(AnchorExpectation),
    Failed,
    Done,
    /// The sandbox ended before.
    Gone,
}

#[derive(Clone, Debug)]
struct Kill {
    op: u128,
    at: At,
    ended: Option<(usize, i64, bool)>,
    round: usize,
    repeats: u8,
}

impl Kill {
    fn new(op: u128) -> Self {
        Kill {
            op,
            at: At::Start,
            ended: None,
            round: 0,
            repeats: REPEATS,
        }
    }

    fn ended(&self) -> Option<Ended> {
        let (node, tenancy, commit_may_land) = self.ended?;
        Some(ended(node, tenancy, commit_may_land))
    }
}

fn ended(node: usize, tenancy: i64, commit_may_land: bool) -> Ended {
    Ended {
        owner: key(node),
        tenancy: tenancy.try_into().unwrap(),
        archive_in_flight: commit_may_land,
    }
}

#[derive(Clone, Debug)]
struct World {
    anchor: Held,
    /// The checkpoints that the store keeps.
    kept: BTreeSet<String>,
    nodes: [Node; NODES],
    drives: Vec<Drive>,
    kills: Vec<Kill>,
    /// The confirms that a server sends beside its answer, with the drive they are of.
    confirms: Vec<(usize, Put)>,
    late: Vec<Call>,
    /// The run a tenant was last told of.
    told: Option<(usize, i64)>,
    /// A kill was answered with success.
    killed: bool,
    /// The assignments that were taken from a silent target.
    passed_over: BTreeSet<i64>,
    wrong: Option<&'static str>,
    /// The open move of the sandbox.
    moving: Option<Move>,
    /// How the commit of the move ended at the store: whether it applied.
    move_applied: Option<bool>,
    faults: u8,
    /// Whether a node may be cut off.
    cuts: bool,
    /// Whether the settler leaves an assignment alone for as long as a server is at it.
    patient: bool,
}

impl World {
    /// A sandbox that is archived at tenancy 0, away from the node it was created on.
    fn archived(faults: u8) -> Self {
        let mut world = World::archiving(faults);
        world
            .put(
                &Put::Archive {
                    node: BIRTH,
                    tenancy: 0,
                },
                Forgotten::Nothing,
            )
            .unwrap();
        world.nodes[BIRTH].row.as_mut().unwrap().state = State::Left;
        world
    }

    /// A sandbox that is paused at the node it was created on, which is about to archive it.
    fn archiving(faults: u8) -> Self {
        let empty = Node {
            row: None,
            attempt: None,
            refuses: -1,
            cut: false,
            withdrawn: false,
        };
        let mut nodes = [empty; NODES];
        nodes[BIRTH].row = Some(Row {
            tenancy: 0,
            state: State::Archives { sent: false },
        });
        World {
            anchor: Held(None),
            kept: BTreeSet::new(),
            nodes,
            drives: vec![Drive::settler()],
            kills: Vec::new(),
            confirms: Vec::new(),
            late: Vec::new(),
            told: None,
            killed: false,
            passed_over: BTreeSet::new(),
            wrong: None,
            moving: None,
            move_applied: None,
            faults,
            cuts: false,
            patient: false,
        }
    }

    /// A sandbox with a replica, whose host was given up. The host has it still.
    fn lost(faults: u8) -> Self {
        let mut world = World::archiving(faults);
        let replica = Command::Replicate(anchor::Replicate {
            caller: key(BIRTH),
            tenancy: 0,
            round: 1,
            artifact_id: "replica".to_owned(),
            manifest_digest: String::new(),
            resume_mode: ResumeMode::MemoryRestore,
            restore_spec: restore_spec(),
            expires_at: 0,
        });
        match anchor::apply(None, &replica, &world.context(Some(BIRTH))) {
            Ok(Decision::Write(anchor)) => world.anchor = Held(anchor.map(Arc::new)),
            other => panic!("{other:?}"),
        }
        world.kept.insert("replica".to_owned());
        world.nodes[BIRTH].row.as_mut().unwrap().state = State::Runs;
        world.nodes[BIRTH].withdrawn = true;
        world
    }

    /// A sandbox whose guest its source has stopped for a move, driven by as many servers.
    fn moving(faults: u8, servers: usize) -> Self {
        let mut world = World::archiving(faults);
        world.nodes[BIRTH].row.as_mut().unwrap().state = State::Moves {
            sent: false,
            given_up: false,
        };
        world.with(std::iter::repeat_n(Drive::mover(), servers))
    }

    fn with(mut self, drives: impl IntoIterator<Item = Drive>) -> Self {
        self.drives.extend(drives);
        self
    }

    /// Leaves the node of its creation and one more.
    fn of_two_nodes(mut self) -> Self {
        self.nodes[NODES - 1].withdrawn = true;
        self
    }

    fn patient(mut self) -> Self {
        self.patient = true;
        self
    }

    fn killed_by(mut self, kills: &[u128]) -> Self {
        self.kills.extend(kills.iter().map(|op| Kill::new(*op)));
        self
    }

    fn context(&self, caller: Option<usize>) -> Context {
        let owner = anchor::owner_of(self.anchor.get()).map(index);
        Context {
            now: 1,
            sandbox_id: "s".to_owned(),
            tenant_id: "t".to_owned(),
            caller_bears_tag: caller == Some(BIRTH),
            caller_withdrawn: caller.is_some_and(|node| self.nodes[node].withdrawn),
            owner_withdrawn: owner.is_some_and(|node| self.nodes[node].withdrawn),
            handoff: self.moving.is_some(),
        }
    }

    /// What the store does of a move beside its anchor.
    fn put_move(&mut self, put: &Put) -> Result<(), Refused> {
        let source = key(BIRTH);
        match *put {
            Put::Move { target } => {
                match self.move_applied {
                    Some(true) => return Ok(()),
                    Some(false) => return Err(Refused::Superseded),
                    None => {}
                }
                let was = self.anchor.clone();
                let archive = Put::Archive {
                    node: BIRTH,
                    tenancy: 0,
                };
                self.put(&archive, Forgotten::Nothing)?;
                let resume = Put::Resume {
                    target,
                    artifact: "archive0".to_owned(),
                    tenancy: 1,
                    op: attempt(MOVE, 1),
                    lost: None,
                };
                if let Err(refused) = self.put(&resume, Forgotten::Nothing) {
                    self.anchor = was;
                    return Err(refused);
                }
                self.move_applied = Some(true);
                self.moving = Some(Move {
                    attempts: vec![attempt_of(target, 1, attempt(MOVE, 1))],
                    is_late: false,
                });
                Ok(())
            }
            Put::Abandon => match *self.move_applied.get_or_insert(false) {
                true => Err(Refused::Superseded),
                false => Ok(()),
            },
            Put::Assign {
                target,
                tenancy,
                op,
                source_closed,
            } => {
                let Some(moving) = &self.moving else {
                    return Err(Refused::Superseded);
                };
                let is_open = !source_closed && !self.nodes[BIRTH].withdrawn;
                let last = moving.attempts.last().unwrap();
                // One that applied answers again, whatever is left of the move.
                if last.operation_id != uuid(op) || last.owner != key(target) {
                    rule_of(&source, &moving.attempts, moving.is_late)
                        .check_assign(&key(target), &uuid(op), is_open, 1)
                        .map_err(|_| Refused::Superseded)?;
                }
                let resume = Command::Resume(anchor::Resume {
                    expect_artifact_id: "archive0".to_owned(),
                    expect_tenancy: tenancy - 1,
                    target: key(target),
                    operation_id: uuid(op),
                    lease_until: 2,
                    replica_of: None,
                    via_handoff: true,
                });
                match anchor::apply(self.anchor.get(), &resume, &self.context(None))? {
                    Decision::Replay => {}
                    Decision::Write(next) => {
                        self.anchor = Held(next.map(Arc::new));
                        let moving = self.moving.as_mut().unwrap();
                        moving.attempts.push(attempt_of(target, tenancy, op));
                    }
                }
                Ok(())
            }
            Put::ConfirmMove { node, tenancy, op } => {
                let confirm = Command::Confirm(anchor::Settle {
                    owner: key(node),
                    tenancy,
                    operation_id: uuid(op),
                    via_handoff: true,
                });
                match anchor::apply(self.anchor.get(), &confirm, &self.context(None))? {
                    Decision::Replay => {}
                    Decision::Write(next) => self.anchor = Held(next.map(Arc::new)),
                }
                self.kept.clear();
                self.moving = None;
                // The migration says from now on that the sandbox runs there.
                self.told = Some((node, tenancy));
                Ok(())
            }
            Put::GiveUpMove => {
                let archived = matches!(self.anchor.get(), Some(SandboxAnchor::ArchivedAnchor(_)));
                if let Some(moving) = &self.moving {
                    let rule = rule_of(&source, &moving.attempts, moving.is_late);
                    if !archived || rule.check_exhaust(1).is_err() {
                        return Err(Refused::Superseded);
                    }
                    self.moving = None;
                }
                Ok(())
            }
            _ => unreachable!("{put:?} is the anchor's alone"),
        }
    }

    fn put(&mut self, put: &Put, forgotten: Forgotten) -> Result<(), Refused> {
        let settled = |node: usize, tenancy: i64, op: u128| anchor::Settle {
            owner: key(node),
            tenancy,
            operation_id: uuid(op),
            via_handoff: false,
        };
        let (caller, command) = match put {
            Put::Archive { node, tenancy } => {
                let archive = anchor::Archive {
                    caller: key(*node),
                    tenancy: *tenancy,
                    artifact_id: format!("archive{tenancy}"),
                    manifest_digest: String::new(),
                    resume_mode: ResumeMode::MemoryRestore,
                    restore_spec: restore_spec(),
                    expires_at: 0,
                };
                (Some(*node), Command::Archive(archive))
            }
            Put::Resume {
                target,
                artifact,
                tenancy,
                op,
                lost,
            } => {
                let resume = anchor::Resume {
                    expect_artifact_id: artifact.clone(),
                    expect_tenancy: tenancy - 1,
                    target: key(*target),
                    operation_id: uuid(*op),
                    lease_until: 2,
                    replica_of: lost.map(key),
                    via_handoff: false,
                };
                (None, Command::Resume(resume))
            }
            Put::Revert {
                node, tenancy, op, ..
            } => (None, Command::Revert(settled(*node, *tenancy, *op))),
            Put::Confirm { node, tenancy, op } => {
                (None, Command::Confirm(settled(*node, *tenancy, *op)))
            }
            Put::Delete { expect, op } => {
                let delete = anchor::Delete {
                    expect: expect.clone(),
                    reason: DeletedReason::Killed,
                    operation_id: op.map(uuid),
                    source: None,
                    restore_spec: None,
                    expires_at: 0,
                };
                (None, Command::Delete(delete))
            }
            Put::Move { .. }
            | Put::Abandon
            | Put::Assign { .. }
            | Put::ConfirmMove { .. }
            | Put::GiveUpMove => return self.put_move(put),
        };
        let mut context = self.context(caller);
        context.handoff &= forgotten != Forgotten::TheMove;
        let decided = anchor::apply(self.anchor.get(), &command, &context)?;
        let Decision::Write(next) = decided else {
            return Ok(());
        };
        match put {
            Put::Archive { tenancy, .. } => {
                self.kept.insert(format!("archive{tenancy}"));
            }
            Put::Resume { artifact, .. } => {
                if forgotten == Forgotten::ToKeepTheArchive {
                    self.kept.remove(artifact);
                }
            }
            Put::Confirm { .. } => self.kept.clear(),
            Put::Delete { .. } => {
                self.kept.clear();
                self.moving = None;
            }
            Put::Revert {
                tenancy,
                lost: true,
                ..
            } => {
                self.passed_over.insert(*tenancy);
            }
            _ => {}
        }
        self.anchor = Held(next.map(Arc::new));
        Ok(())
    }

    fn take(&mut self, call: &Call, forgotten: Forgotten) -> Answer {
        match call {
            Call::Store(put) => Answer::Written(self.put(put, forgotten)),
            Call::Restore { node, tenancy } => {
                self.nodes[*node].restore(*tenancy);
                Answer::Taken
            }
            Call::Fence { node, tenancy } => Answer::Fenced(self.nodes[*node].fence(*tenancy)),
            Call::Kill { node, op } => Answer::Killed(self.nodes[*node].end(Some(*op))),
        }
    }

    /// Forgets what makes no difference any more.
    fn settle(&mut self) {
        self.late.sort_by_cached_key(|call| format!("{call:?}"));
        for kill in &mut self.kills {
            match kill.at {
                At::Done | At::Gone => kill.repeats = 0,
                At::Failed => {}
                _ => continue,
            }
            (kill.ended, kill.round) = (None, 0);
        }
    }

    /// What has to hold at any time.
    fn check(&self) -> Result<(), String> {
        if let Some(wrong) = self.wrong {
            return Err(wrong.to_owned());
        }
        if self.killed
            && !matches!(
                self.anchor.get(),
                None | Some(SandboxAnchor::DeletedAnchor(_))
            )
        {
            return Err("a kill was answered, and the sandbox has an anchor".to_owned());
        }
        let needed = match self.anchor.get() {
            Some(SandboxAnchor::ArchivedAnchor(a)) => Some(&a.artifact_id),
            Some(SandboxAnchor::ActiveAnchor(a)) => a.pending.as_ref().map(|p| &p.artifact_id),
            Some(SandboxAnchor::DeletedAnchor(_)) | None => None,
        };
        if needed.is_some_and(|artifact| !self.kept.contains(artifact)) {
            return Err("the anchor names a checkpoint that is gone".to_owned());
        }
        let at_source = self.nodes[BIRTH].row;
        if self.move_applied == Some(true)
            && at_source.is_some_and(|row| row.tenancy == 0 && row.state == State::Runs)
        {
            return Err("a guest runs at the source of its move, which committed".to_owned());
        }
        for (n, node) in self.nodes.iter().enumerate() {
            let Some(tenancy) = node.live() else { continue };
            if judge(self.anchor.get(), &run(n, tenancy)) == Verdict::Conflict {
                return Err("two nodes run the sandbox at one tenancy".to_owned());
            }
        }
        if let Some((node, tenancy)) = self.told {
            let row = self.nodes[node].row;
            let ended =
                row.is_some_and(|row| matches!(row.state, State::Ended { by: Some(_), .. }));
            let stands = match self.anchor.get() {
                Some(SandboxAnchor::ActiveAnchor(a)) => {
                    index(&a.owner) == node && a.tenancy == tenancy.to_string()
                }
                Some(SandboxAnchor::DeletedAnchor(_)) => true,
                Some(SandboxAnchor::ArchivedAnchor(_)) | None => false,
            };
            // Who hears a target that others found silent answers before the store does.
            if !stands && !ended && !self.passed_over.contains(&tenancy) {
                return Err("a tenant was told of a run that the anchor does not name".to_owned());
            }
        }
        Ok(())
    }

    /// What has to hold once nobody has anything left to do.
    fn check_end(&self) -> Result<(), String> {
        let live: Vec<(usize, i64)> = (self.nodes.iter().enumerate())
            .filter_map(|(n, node)| Some((n, node.live()?)))
            .collect();
        let right = match self.anchor.get() {
            Some(SandboxAnchor::ActiveAnchor(a)) => {
                let named = (index(&a.owner), tenancy_of(self.anchor.get().unwrap()));
                a.pending.is_none() && live == [named]
            }
            Some(SandboxAnchor::ArchivedAnchor(_) | SandboxAnchor::DeletedAnchor(_)) => {
                live.is_empty()
            }
            // It never had an anchor: it runs where it was created, or it was killed there.
            None => {
                let over = |row: Row| matches!(row.state, State::Ended { .. });
                live == [(BIRTH, 0)] || live.is_empty() && self.nodes[BIRTH].row.is_some_and(over)
            }
        };
        if right && !(self.killed && !live.is_empty()) {
            Ok(())
        } else {
            Err(format!("at the end the sandbox runs at {live:?}"))
        }
    }
}

fn run(node: usize, tenancy: i64) -> Run {
    Run {
        owner: key(node),
        tenancy: tenancy.try_into().unwrap(),
    }
}

/// The steps out of a world.
struct Steps<'a> {
    from: &'a World,
    forgotten: Forgotten,
    to: Vec<(String, World)>,
}

impl Steps<'_> {
    /// Something that happens in one process.
    fn step(&mut self, what: impl Into<String>, act: impl FnOnce(&mut World)) {
        let mut world = self.from.clone();
        act(&mut world);
        self.to.push((what.into(), world));
    }

    /// Something that goes wrong, while there is a fault left.
    fn fault(&mut self, what: impl Into<String>, act: impl FnOnce(&mut World)) {
        if self.from.faults > 0 {
            self.step(what, |world| {
                world.faults -= 1;
                act(world);
            });
        }
    }

    /// A call, in each way that it can go. `then` hears the answer, where one arrives.
    fn call(&mut self, who: &str, call: Call, then: impl Fn(&mut World, Option<Answer>)) {
        let forgotten = self.forgotten;
        if call.node().is_some_and(|node| self.from.nodes[node].cut) {
            self.step(format!("{who}: {call:?} reaches nobody"), |w| then(w, None));
            return;
        }
        self.step(format!("{who}: {call:?}"), |w| {
            let answer = w.take(&call, forgotten);
            then(w, Some(answer));
        });
        self.fault(format!("{who}: {call:?}, the answer is lost"), |w| {
            w.take(&call, forgotten);
            then(w, None);
        });
        // One that is lost is one that has not arrived yet.
        self.fault(format!("{who}: {call:?} is late"), |w| {
            w.late.push(call.clone());
            then(w, None);
        });
    }

    /// Every step, and whether the late calls alone are left. What is lost for good is a call that
    /// never arrives: the end has to be right without it.
    fn all(from: &World, forgotten: Forgotten) -> (Vec<(String, World)>, bool) {
        let to = Vec::new();
        let mut steps = Steps {
            from,
            forgotten,
            to,
        };
        steps.late();
        let late = steps.to.len();
        steps.confirms();
        for node in 0..NODES {
            steps.node(node);
        }
        for drive in 0..from.drives.len() {
            steps.drive(drive);
        }
        for kill in 0..from.kills.len() {
            steps.kill(kill);
        }
        let mut to = steps.to;
        to.iter_mut().for_each(|(_, world)| world.settle());
        let quiet = to.len() == late;
        (to, quiet)
    }

    fn late(&mut self) {
        let forgotten = self.forgotten;
        for (n, call) in self.from.late.iter().enumerate() {
            if call.node().is_none_or(|node| !self.from.nodes[node].cut) {
                self.step(format!("{call:?} arrives after all"), |w| {
                    let call = w.late.remove(n);
                    w.take(&call, forgotten);
                });
            }
        }
    }

    fn confirms(&mut self) {
        for (n, (of, put)) in self.from.confirms.iter().enumerate() {
            let who = format!("server {of}");
            self.call(&who, Call::Store(put.clone()), |w, answer| {
                if answer.is_some() {
                    w.confirms.remove(n);
                }
            });
            self.fault(format!("{who} stops before its confirm"), |w| {
                w.confirms.remove(n);
            });
        }
    }

    fn node(&mut self, n: usize) {
        let node = self.from.nodes[n];
        if node.cut {
            self.step(format!("n{n} is back"), |w| w.nodes[n].cut = false);
        } else if self.from.cuts && (n != BIRTH || self.from.moving.is_some()) {
            self.fault(format!("n{n} is cut off"), |w| w.nodes[n].cut = true);
        }
        let Some(row) = node.row else { return };
        let set = |state: State| {
            move |w: &mut World| {
                w.nodes[n].row.as_mut().unwrap().state = state;
            }
        };
        if row.state == State::Restoring {
            self.step(format!("n{n} has restored it"), set(State::Runs));
            self.fault(format!("n{n} cannot restore it"), |w| {
                w.nodes[n].end(None);
                // Nothing ran: nothing is owed.
                w.nodes[n].row = None;
            });
        }
        if node.cut {
            return;
        }
        if let State::Archives { .. } = row.state {
            let tenancy = row.tenancy;
            let archive = Call::Store(Put::Archive { node: n, tenancy });
            self.call(&format!("n{n}"), archive, |w, answer| {
                let state = match answer {
                    // The commit stands, or the anchor is somebody else's: the run is over here.
                    Some(_) => State::Left,
                    None => State::Archives { sent: true },
                };
                w.nodes[n].row.as_mut().unwrap().state = state;
            });
        }
        if let State::Moves { sent, given_up } = row.state {
            self.source(n, sent, given_up);
        } else if let Some(tenancy) = node.live()
            && let Verdict::Obsolete(why) = judge(self.from.anchor.get(), &run(n, tenancy))
        {
            self.step(format!("the run at n{n} is obsolete, {why:?}"), |w| {
                w.nodes[n].end(None);
                w.nodes[n].row.as_mut().unwrap().state = State::Left;
            });
        }
        if let State::Ended {
            by,
            commit_may_land,
            owed: true,
        } = row.state
        {
            let run = ended(n, row.tenancy, commit_may_land);
            let expect = match on_report(&run, by.is_some(), self.from.anchor.get()) {
                EndStep::Wait => return,
                EndStep::Over => None,
                EndStep::Bury(expect) => Some(expect),
            };
            let forgotten = self.forgotten;
            self.step(format!("n{n} reports the end of its run"), |w| {
                if let Some(expect) = expect {
                    w.put(&Put::Delete { expect, op: by }, forgotten).unwrap();
                }
                set(State::Ended {
                    by,
                    commit_may_land,
                    owed: false,
                })(w);
            });
        }
    }

    /// The source of a move, with its guest stopped until the commit is decided.
    fn source(&mut self, n: usize, sent: bool, given_up: bool) {
        let who = format!("n{n}");
        let set = move |w: &mut World, state: State| {
            w.nodes[n].row.as_mut().unwrap().state = state;
        };
        if given_up {
            self.call(&who, Call::Store(Put::Abandon), |w, answer| match answer {
                Some(Answer::Written(Ok(()))) => set(w, State::Runs),
                Some(_) => set(w, State::Left),
                None => {}
            });
            return;
        }
        let target = 1;
        self.call(&who, Call::Store(Put::Move { target }), |w, answer| {
            let state = match answer {
                Some(Answer::Written(Ok(()) | Err(Refused::Deleted))) => State::Left,
                Some(_) => State::Runs,
                None => State::Moves {
                    sent: true,
                    given_up: false,
                },
            };
            set(w, state);
        });
        // Where an earlier copy applied, the server says so instead.
        if self.from.move_applied != Some(true) {
            let forgotten = self.forgotten;
            self.step(format!("{who} hears that its commit is refused"), |w| {
                let state = match forgotten {
                    Forgotten::TheAbandon => State::Runs,
                    _ => State::Moves {
                        sent,
                        given_up: true,
                    },
                };
                set(w, state);
            });
        }
    }

    fn drive(&mut self, i: usize) {
        let from = self.from;
        let drive = &from.drives[i];
        let role = drive.role;
        let who = match role {
            Role::Settles => "the settler".to_owned(),
            Role::Resumes | Role::Moves => format!("server {i}"),
        };
        let served = || {
            let mut drives = from.drives.iter();
            drives.any(|d| d.role == Role::Resumes && d.over.is_none())
        };
        // What a move has pending is the move's to settle.
        let waits = from.moving.is_some() || from.patient && served();
        if drive.over.is_some() || role == Role::Settles && waits {
            return;
        }
        match role {
            Role::Settles => {}
            Role::Resumes => {
                self.fault(format!("{who} stops"), |w| w.drives[i].end("stopped"));
            }
            // The admin worker asks for the next advance.
            Role::Moves if drive.seen.is_none() => {}
            Role::Moves => {
                self.fault(format!("{who} stops"), |w| w.drives[i] = Drive::mover());
            }
        }
        if let Some((node, tenancy)) = drive.send {
            self.call(&who, Call::Restore { node, tenancy }, |w, _| {
                w.drives[i].send = None;
            });
            return;
        }
        if let Some(put) = &drive.writing {
            let forgotten = self.forgotten;
            self.call(&who, Call::Store(put.clone()), |w, answer| {
                // An answer that does not come is asked for with the same write.
                let Some(Answer::Written(written)) = answer else {
                    return;
                };
                let held = w.anchor.clone();
                let drive = &mut w.drives[i];
                let put = drive.writing.take().unwrap();
                drive.seen = None;
                if written.is_err() {
                    return;
                }
                if role != Role::Settles {
                    drive.seen = Some(held);
                }
                match put {
                    Put::Resume {
                        target, tenancy, ..
                    } => {
                        drive.own.insert(tenancy);
                        if forgotten != Forgotten::TheAnchorFirst {
                            drive.send = Some((target, tenancy));
                        }
                    }
                    Put::Assign {
                        target,
                        tenancy,
                        op,
                        ..
                    } => {
                        drive.attempts.push(attempt_of(target, tenancy, op));
                        (drive.send, drive.sent) = (Some((target, tenancy)), true);
                    }
                    Put::ConfirmMove { .. } | Put::GiveUpMove => *drive = Drive::mover(),
                    _ => {}
                }
            });
            return;
        }
        if role == Role::Moves {
            self.advance(i, &who);
            return;
        }
        let over = |why: &'static str| move |w: &mut World| w.drives[i].end(why);
        match drive.seen.as_ref().map(Held::get) {
            None => {
                let pending = matches!(from.anchor.get(),
                    Some(SandboxAnchor::ActiveAnchor(a)) if a.pending.is_some());
                if pending || role != Role::Settles {
                    self.step(format!("{who} reads the anchor"), |w| {
                        w.drives[i].seen = Some(w.anchor.clone());
                    });
                }
            }
            Some(Some(SandboxAnchor::ArchivedAnchor(a))) => {
                let tenancy: i64 = a.tenancy.parse().unwrap();
                self.start(i, &who, &a.artifact_id, tenancy, None);
            }
            Some(Some(SandboxAnchor::ActiveAnchor(a))) if a.pending.is_some() => {
                let at = (index(&a.owner), a.tenancy.parse().unwrap());
                self.settle(i, &who, at, a.pending.as_ref().unwrap().operation_id);
            }
            Some(Some(SandboxAnchor::ActiveAnchor(a))) => match &a.replica {
                Some(replica) if drive.lost == Some(index(&a.owner)) => {
                    let tenancy: i64 = a.tenancy.parse().unwrap();
                    self.start(i, &who, &replica.artifact_id, tenancy, drive.lost);
                }
                _ => self.step(format!("{who}: the sandbox runs"), over("moved")),
            },
            Some(Some(SandboxAnchor::DeletedAnchor(_)) | None) => {
                self.step(format!("{who}: there is no archive"), over("moved"));
            }
        }
    }

    /// The next step of a committed move.
    fn advance(&mut self, i: usize, who: &str) {
        let from = self.from;
        let drive = &from.drives[i];
        let Some(seen) = &drive.seen else {
            if let Some(moving) = &from.moving {
                self.step(format!("{who} reads the move"), |w| {
                    let drive = &mut w.drives[i];
                    drive.seen = Some(from.anchor.clone());
                    drive.attempts.clone_from(&moving.attempts);
                });
                if !moving.is_late {
                    self.fault("the window of the move ends", |w| {
                        w.moving.as_mut().unwrap().is_late = true;
                    });
                }
            }
            return;
        };
        match seen.get() {
            Some(SandboxAnchor::ActiveAnchor(a))
                if let Some(pending) = &a.pending
                    && let mut attempts = drive.attempts.iter()
                    && attempts.any(|a| a.operation_id == pending.operation_id) =>
            {
                let at = (index(&a.owner), a.tenancy.parse().unwrap());
                self.settle(i, who, at, pending.operation_id);
            }
            Some(SandboxAnchor::ArchivedAnchor(a)) => {
                self.assign(i, who, a.tenancy.parse().unwrap());
            }
            _ => self.step(format!("{who}: the move is over"), |w| {
                w.drives[i] = Drive::mover();
            }),
        }
    }

    /// Gives the sandbox of a move to the next node.
    fn assign(&mut self, i: usize, who: &str, left: i64) {
        let from = self.from;
        let drive = &from.drives[i];
        let source_key = key(BIRTH);
        let is_late = from.moving.as_ref().is_some_and(|moving| moving.is_late);
        let rule = rule_of(&source_key, &drive.attempts, is_late);
        let home = &from.nodes[BIRTH];
        // Of a source that says nothing, one server knows that it is silent and another does not.
        let sources: &[Source] = match (home.withdrawn, home.cut) {
            (true, _) => &[Source::Gone],
            (_, true) => &[Source::Gone, Source::Unsure],
            _ => &[Source::Open],
        };
        for source in sources {
            let (or_source, is_open, source_closed) = match rule.turn(*source, 1) {
                Turn::GiveUp => {
                    self.step(format!("{who} gives the move up"), |w| {
                        w.drives[i].writing = Some(Put::GiveUpMove);
                    });
                    continue;
                }
                Turn::Wait => {
                    self.step(format!("{who} waits for the source"), |w| {
                        w.drives[i] = Drive::mover();
                    });
                    continue;
                }
                Turn::Source => (true, false, false),
                Turn::Another {
                    or_source,
                    source_closed,
                } => (or_source, true, source_closed),
            };
            let had = |n: usize| drive.attempts.iter().any(|a| a.owner == key(n));
            let others = (1..NODES).filter(|n| {
                let node = &from.nodes[*n];
                is_open && !had(*n) && !node.withdrawn && !node.cut
            });
            // Any of the others may have no room.
            let targets: Vec<usize> = others.chain(or_source.then_some(BIRTH)).collect();
            if targets.is_empty() {
                self.step(format!("{who}: no node takes it now"), |w| {
                    w.drives[i] = Drive::mover();
                });
            }
            for target in targets {
                self.step(format!("{who} chooses n{target}"), |w| {
                    w.drives[i].writing = Some(Put::Assign {
                        target,
                        tenancy: left + 1,
                        op: attempt(MOVE, left + 1),
                        source_closed,
                    });
                });
            }
        }
    }

    /// Chooses the next target of a drive.
    fn start(&mut self, i: usize, who: &str, artifact: &str, left: i64, lost: Option<usize>) {
        let drive = &self.from.drives[i];
        let (request, tenancy) = (drive.request, left + 1);
        let next = |n: &usize| !drive.tried.contains(n) && !self.from.nodes[*n].withdrawn;
        let mut targets: Vec<usize> = (0..NODES).filter(next).collect();
        // Of nodes that nothing happened to, one stands for all.
        let mut fresh = 0;
        targets.retain(|n| {
            let node = &self.from.nodes[*n];
            let named = |other: &Drive| matches!(other.writing, Some(Put::Resume { target, .. }) if target == *n);
            let used = node.row.is_some()
                || node.attempt.is_some()
                || node.refuses >= 0
                || node.cut
                || self.from.drives.iter().any(named);
            fresh += usize::from(!used);
            used || fresh == 1
        });
        if targets.is_empty() || drive.tried.len() >= TARGETS {
            self.step(format!("{who}: no node restored it"), |w| {
                w.drives[i].end("refused");
            });
            return;
        }
        let forgotten = self.forgotten;
        for target in targets {
            self.step(format!("{who} chooses n{target}"), |w| {
                let drive = &mut w.drives[i];
                drive.writing = Some(Put::Resume {
                    target,
                    artifact: artifact.to_owned(),
                    tenancy,
                    op: attempt(request, tenancy),
                    lost,
                });
                if forgotten == Forgotten::TheAnchorFirst {
                    drive.send = Some((target, tenancy));
                }
            });
        }
    }

    /// Follows a pending restore.
    fn settle(&mut self, i: usize, who: &str, (node, tenancy): (usize, i64), op: Uuid) {
        let from = self.from;
        let drive = &from.drives[i];
        let op = u128::from_be_bytes(*op.as_bytes());
        let Some(word) = drive.word else {
            let target = &from.nodes[node];
            let word = if target.withdrawn {
                Evidence::Withdrawn
            } else if target.cut {
                Evidence::Silent
            } else {
                Evidence::Status(target.status(tenancy))
            };
            self.step(format!("{who} hears of n{node}: {word:?}"), |w| {
                w.drives[i].word = Some(word);
            });
            return;
        };
        let is_moving = drive.role == Role::Moves;
        let unknown = word == Evidence::Status(NodeRestoreState::Unknown);
        if is_moving && unknown && !drive.sent {
            self.step(format!("{who}: n{node} was not asked"), |w| {
                let drive = &mut w.drives[i];
                (drive.send, drive.sent, drive.word) = (Some((node, tenancy)), true, None);
            });
            return;
        }
        let known = Attempt {
            age_ms: 1,
            lease_over: false,
            // A resume leaves to a move what the move began.
            of_migration: drive.role == Role::Resumes
                && !drive.own.contains(&tenancy)
                && from.moving.is_some(),
            answered: from.told == Some((node, tenancy)),
        };
        let action = match settle(word, known, 0) {
            SettleAction::Fence if self.forgotten == Forgotten::TheFence => SettleAction::Revert,
            action => action,
        };
        match action {
            SettleAction::Confirm => self.step(format!("{who}: it runs at n{node}"), |w| {
                let confirm = Put::Confirm { node, tenancy, op };
                let drive = &mut w.drives[i];
                drive.word = None;
                match drive.role {
                    Role::Settles => drive.writing = Some(confirm),
                    Role::Moves => {
                        drive.writing = Some(Put::ConfirmMove { node, tenancy, op });
                    }
                    Role::Resumes => {
                        drive.end("ready");
                        w.told = Some((node, tenancy));
                        w.confirms.push((i, confirm));
                    }
                }
            }),
            SettleAction::Revert | SettleAction::PassOver => {
                self.step(format!("{who} takes it back from n{node}"), |w| {
                    let drive = &mut w.drives[i];
                    drive.word = None;
                    let lost = action == SettleAction::PassOver;
                    if drive.role == Role::Resumes && (lost || drive.own.contains(&tenancy)) {
                        drive.tried.insert(node);
                    }
                    drive.writing = Some(Put::Revert {
                        node,
                        tenancy,
                        op,
                        lost,
                    });
                });
            }
            SettleAction::Fence => {
                self.call(who, Call::Fence { node, tenancy }, |w, answer| {
                    w.drives[i].word = match answer {
                        Some(Answer::Fenced(outcome)) => Some(Evidence::Fenced(outcome)),
                        _ => None,
                    };
                });
            }
            SettleAction::Wait => self.step(format!("{who} waits"), |w| {
                let drive = &mut w.drives[i];
                (drive.word, drive.seen, drive.sent) = (None, None, false);
            }),
        }
    }

    fn kill(&mut self, i: usize) {
        let from = self.from;
        let kill = &from.kills[i];
        let (op, who) = (kill.op, format!("kill {}", kill.op));
        let to = |at: At| move |w: &mut World| w.kills[i].at = at;
        let done = |w: &mut World| {
            w.kills[i].at = At::Done;
            w.killed = true;
        };
        let forgotten = self.forgotten;
        match kill.at.clone() {
            At::Done | At::Gone => {}
            At::Failed if kill.repeats == 0 => {}
            At::Failed => self.step(format!("{who} is sent again"), |w| {
                w.kills[i] = Kill {
                    repeats: w.kills[i].repeats - 1,
                    ..Kill::new(op)
                };
            }),
            // Whatever node a hint names.
            At::Start => {
                for n in (0..NODES).filter(|n| *n == BIRTH || from.nodes[*n].row.is_some()) {
                    self.step(format!("{who} starts at n{n}"), to(At::Ask(n)));
                }
            }
            At::Ask(n) if from.nodes[n].cut || from.nodes[n].withdrawn => {
                self.step(format!("{who}: n{n} is not there"), to(At::Look));
            }
            At::Ask(node) => self.call(&who, Call::Kill { node, op }, |w, answer| {
                let kill = &mut w.kills[i];
                kill.at = match answer {
                    Some(Answer::Killed(Some((tenancy, commit)))) => {
                        kill.ended = Some((node, tenancy, commit));
                        match ended(node, tenancy, commit).anchor_to_expect() {
                            Some(expect) if forgotten != Forgotten::TheTombstone => {
                                At::Write(expect)
                            }
                            _ => return done(w),
                        }
                    }
                    Some(_) if node == BIRTH => At::Look,
                    Some(_) => At::Ask(BIRTH),
                    None => At::Failed,
                };
            }),
            At::Look => {
                let step = on_anchor(uuid(op), kill.ended().as_ref(), from.anchor.get());
                let unheard = from.nodes[BIRTH].cut || from.nodes[BIRTH].withdrawn;
                self.step(format!("{who} reads the anchor"), |w| match step {
                    KillStep::Bury(expect) => w.kills[i].at = At::Write(expect),
                    KillStep::End { owner, expect } => {
                        w.kills[i].at = At::End(index(&owner), expect);
                    }
                    KillStep::Fence(assignment) => w.kills[i].at = At::Fence(assignment),
                    KillStep::Replay(_) => done(w),
                    KillStep::Gone => w.kills[i].at = At::Gone,
                    KillStep::CancelCreate if unheard => w.kills[i].at = At::Failed,
                    KillStep::CancelCreate => {
                        w.wrong = Some("a kill was told that there is no such sandbox");
                    }
                });
            }
            At::End(node, expect) if from.nodes[node].withdrawn => {
                self.step(format!("{who}: n{node} is gone"), to(At::Write(expect)));
            }
            At::End(node, expect) => {
                self.call(&who, Call::Kill { node, op }, |w, answer| {
                    w.kills[i].at = match answer {
                        Some(Answer::Killed(run)) => {
                            let run = run.map(|(tenancy, commit)| (node, tenancy, commit));
                            w.kills[i].ended = run.or(w.kills[i].ended);
                            At::Write(expect.clone())
                        }
                        _ => At::Failed,
                    };
                });
            }
            At::Fence(assignment) => {
                let node = index(&assignment.owner);
                let expect = assignment.expectation();
                if from.nodes[node].withdrawn {
                    self.step(format!("{who}: n{node} is gone"), to(At::Write(expect)));
                    return;
                }
                let tenancy = assignment.tenancy.parse().unwrap();
                self.call(&who, Call::Fence { node, tenancy }, |w, answer| {
                    w.kills[i].at = match answer {
                        Some(Answer::Fenced(outcome)) => match on_fence(outcome) {
                            FenceStep::End => At::Fenced(assignment.clone()),
                            FenceStep::Bury => At::Write(expect.clone()),
                        },
                        _ => At::Failed,
                    };
                });
            }
            At::Fenced(assignment) => {
                let node = index(&assignment.owner);
                self.call(&who, Call::Kill { node, op }, |w, answer| {
                    w.kills[i].at = match answer {
                        Some(Answer::Killed(Some((tenancy, commit)))) => {
                            w.kills[i].ended = Some((node, tenancy, commit));
                            At::Write(assignment.expectation())
                        }
                        Some(_) => At::Fence(assignment.clone()),
                        None => At::Failed,
                    };
                });
            }
            At::Write(expect) => {
                let put = Put::Delete {
                    expect,
                    op: Some(op),
                };
                self.call(&who, Call::Store(put), |w, answer| {
                    let kill = &mut w.kills[i];
                    kill.at = match answer {
                        Some(Answer::Written(Ok(()))) => return done(w),
                        Some(_) if kill.round + 1 < agentrun_cp_rules::kill::ROUNDS => {
                            kill.round += 1;
                            At::Look
                        }
                        _ => At::Failed,
                    };
                });
            }
        }
    }
}

/// The identity of a resume's attempt: the same for every server that has the request.
fn attempt(request: u128, tenancy: i64) -> u128 {
    request * 100 + u128::try_from(tenancy).unwrap()
}

/// Hashes what is written to it.
struct Text(DefaultHasher);

impl fmt::Write for Text {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.write(text.as_bytes());
        Ok(())
    }
}

/// Takes every step out of every state. Answers how many states there are, or the shortest way to
/// one that is wrong.
fn explore(first: World, forgotten: Forgotten) -> Result<usize, String> {
    let hash = |world: &World| {
        let mut text = Text(DefaultHasher::new());
        fmt::write(&mut text, format_args!("{world:?}")).unwrap();
        text.0.finish()
    };
    let mut seen = HashMap::from([(hash(&first), 0)]);
    // How each state was first reached.
    let mut from: Vec<(usize, String)> = vec![(0, String::new())];
    let mut back: Vec<Vec<usize>> = vec![Vec::new()];
    let mut ends = Vec::new();
    let mut open = VecDeque::from([(0, first)]);
    let way = |from: &[(usize, String)], mut at: usize, last: &World, why: &str| {
        let mut steps = Vec::new();
        while at != 0 {
            steps.push(from[at].1.clone());
            at = from[at].0;
        }
        steps.reverse();
        format!("{why}\n  {}\n{last:#?}", steps.join("\n  "))
    };
    while let Some((at, world)) = open.pop_front() {
        assert!(from.len() < MOST, "the model has outgrown a test");
        world.check().map_err(|why| way(&from, at, &world, &why))?;
        let (next, quiet) = Steps::all(&world, forgotten);
        if quiet {
            world
                .check_end()
                .map_err(|why| way(&from, at, &world, &why))?;
            ends.push(at);
        }
        for (what, next) in next {
            let id = *seen.entry(hash(&next)).or_insert_with(|| {
                from.push((at, what));
                back.push(Vec::new());
                open.push_back((from.len() - 1, next));
                from.len() - 1
            });
            back[id].push(at);
        }
    }
    // Nobody waits for ever: an end is reached from everywhere.
    let mut ending = vec![false; from.len()];
    while let Some(at) = ends.pop() {
        if !std::mem::replace(&mut ending[at], true) {
            ends.extend(&back[at]);
        }
    }
    match ending.iter().position(|ends| !ends) {
        Some(stuck) => {
            let mut steps = Vec::new();
            let mut at = stuck;
            while at != 0 {
                steps.push(from[at].1.clone());
                at = from[at].0;
            }
            steps.reverse();
            Err(format!("no end is reached\n  {}", steps.join("\n  ")))
        }
        None => Ok(from.len()),
    }
}

fn holds(what: &str, first: World) {
    match explore(first, Forgotten::Nothing) {
        Ok(states) => println!("{what}: {states} states"),
        Err(why) => panic!("{what}: {why}"),
    }
}

fn found(forgotten: Forgotten, first: World, want: &str) {
    match explore(first, forgotten) {
        Ok(states) => panic!("{forgotten:?} was not found in {states} states"),
        Err(why) => assert!(why.starts_with(want), "{forgotten:?}: {why}"),
    }
}

#[test]
fn an_archived_resume_ends_in_one_run_or_the_archive() {
    let of = |faults| World::archived(faults).with([Drive::new(1)]);
    holds("one resume of three nodes", of(2).patient());
    holds("one resume beside the settler", of(1).of_two_nodes());
}

#[test]
fn a_target_that_is_cut_off_and_comes_back_has_no_second_run() {
    let of = |faults| World {
        cuts: true,
        ..World::archived(faults).with([Drive::new(1)])
    };
    holds("a target that is cut off, and one more", of(2).patient());
    holds("a target cut off beside the settler", of(1).of_two_nodes());
}

fn two_resumes(second: u128) {
    let world = World::archived(1).with([Drive::new(1), Drive::new(second)]);
    holds("two resumes", world.of_two_nodes().patient());
}

#[test]
fn two_requests_to_resume_start_one_run() {
    two_resumes(2);
}

#[test]
fn a_resume_that_came_to_two_servers_starts_one_run() {
    two_resumes(1);
}

#[test]
fn a_kill_ends_a_sandbox_whose_archive_is_on_its_way() {
    holds("a kill and an archive", World::archiving(2).killed_by(&[1]));
    holds("two kills", World::archiving(1).killed_by(&[1, 2]));
}

#[test]
fn a_kill_ends_a_sandbox_that_is_being_resumed() {
    let world = World::archived(1).with([Drive::new(1)]).killed_by(&[1]);
    holds("a kill and a resume", world.of_two_nodes().patient());
}

#[test]
fn a_replica_is_restored_once_though_its_host_comes_back() {
    let drive = Drive {
        lost: Some(BIRTH),
        ..Drive::new(1)
    };
    holds("a lost host", World::lost(2).with([drive]));
}

#[test]
fn a_move_ends_in_one_place_whatever_order_and_whatever_fails() {
    holds("a move by one server", World::moving(2, 1));
    holds("a move by two servers", World::moving(2, 2));
}

#[test]
fn a_move_whose_nodes_are_cut_off_and_come_back_has_one_run() {
    let of = |faults, servers| World {
        cuts: true,
        ..World::moving(faults, servers)
    };
    holds("a node cut off, one server", of(2, 1));
    holds("a node cut off, two servers", of(1, 2));
}

#[test]
fn a_kill_ends_a_sandbox_that_moves() {
    let world = World::moving(1, 1).killed_by(&[1]);
    holds("a kill and a move", world.of_two_nodes());
}

#[test]
fn a_resume_takes_nothing_from_the_move_it_meets() {
    let world = World::moving(1, 1).with([Drive::new(1)]);
    holds("a resume and a move", world.of_two_nodes().patient());
}

#[test]
fn a_rule_that_is_forgotten_is_found() {
    let resumed = World::archived(1).with([Drive::new(1), Drive::new(2)]);
    found(
        Forgotten::TheFence,
        resumed.clone(),
        "a tenant was told of a run that the anchor does not name",
    );
    found(
        Forgotten::TheAnchorFirst,
        resumed.clone(),
        "two nodes run the sandbox at one tenancy",
    );
    found(
        Forgotten::ToKeepTheArchive,
        resumed,
        "the anchor names a checkpoint that is gone",
    );
    found(
        Forgotten::TheTombstone,
        World::archiving(1).killed_by(&[1]),
        "a kill was answered, and the sandbox has an anchor",
    );
    found(
        Forgotten::TheAbandon,
        World::moving(1, 1),
        "a guest runs at the source of its move, which committed",
    );
    found(
        Forgotten::TheMove,
        World::moving(1, 1).with([Drive::new(1)]).patient(),
        "no end is reached",
    );
}
