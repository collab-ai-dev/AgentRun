#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::schedules::every_order;

#[test]
fn every_seed_keeps_one_decision_one_owner_and_positive_evidence() {
    let mut total = MobilityReport::default();
    for seed in 0..48 {
        let report = run(seed, 12, &Servers::default()).unwrap();
        assert!(
            report.violations.is_empty(),
            "seed {seed}: {:?}",
            report.violations
        );
        total.committed += report.committed;
        total.abandoned += report.abandoned;
        total.reverted += report.reverted;
        total.confirmed += report.confirmed;
        total.exhausted += report.exhausted;
        total.replicas += report.replicas;
        total.stale += report.stale;
        total.silent_refusals += report.silent_refusals;
        total.recoveries += report.recoveries;
    }
    // Every branch of the workload ran.
    for (what, count) in [
        ("committed", total.committed),
        ("abandoned", total.abandoned),
        ("reverted", total.reverted),
        ("confirmed", total.confirmed),
        ("replicas", total.replicas),
        ("stale", total.stale),
        ("silent refusals", total.silent_refusals),
        ("recoveries", total.recoveries),
    ] {
        assert!(count > 0, "no {what} in 48 seeds: {total:?}");
    }
}

#[test]
fn a_seed_is_one_run() {
    assert_eq!(
        run(7, 8, &Servers::default()).unwrap(),
        run(7, 8, &Servers::default()).unwrap()
    );
}

/// Who steps in one handoff, each through its own steps in order.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Actor {
    /// The source commits; its answer is lost, and it sends the commit again.
    Source,
    /// It gives up instead: the source abandons its attempt, or the operator aborts.
    GivesUp,
    /// The first target restores, and then confirms.
    Target,
    /// The coordinator fences the first target and takes the attempt back, assigns the second
    /// one, and that one confirms.
    Coordinator,
}

const ACTORS: [Actor; 4] = [
    Actor::Source,
    Actor::GivesUp,
    Actor::Target,
    Actor::Coordinator,
];
const STEPS: [usize; 4] = [2, 1, 2, 3];
/// The merges of the four: `8! / (2! 1! 2! 3!)`.
const ORDERS: usize = 1_680;

const SOURCE: usize = 0;
const FIRST: usize = 1;
const SECOND: usize = 2;

/// One handoff: what each side sends, and what each node holds. The store decides; the nodes are
/// the least that a node is.
struct Handoff {
    sandbox: String,
    requests: HandoffRequests,
    aborts: bool,
    asks_first: bool,
    /// The nodes the sandbox runs on: the source holds it stopped until it knows.
    runs_on: Vec<usize>,
    is_fenced: bool,
    second: Option<Uuid>,
    /// Whether the store took the commit.
    is_committed: bool,
}

impl Handoff {
    fn confirm(&self, run: &Run, node: usize, tenancy: u64, operation: Uuid) -> bool {
        let confirm: HandoffConfirmRequest = decode(json!({
            "owner": key_json(&run.nodes[node]),
            "tenancy": tenancy.to_string(),
            "operation_id": operation.to_string(),
            "mode": "running",
            "execution_id": null,
            "activated_at_ms": run.now(),
            "after_commit_ms": 30
        }))
        .unwrap();
        run.store
            .direct(Access::Write, &|tx| {
                handoffs::confirm(tx, &self.sandbox, &confirm)
            })
            .is_ok()
    }

    /// Whether the anchor names `node` as the target of a restore that nobody proved yet.
    fn is_pending_on(&self, run: &Run, node: usize) -> bool {
        matches!(run.anchor(&self.sandbox), Some(SandboxAnchor::ActiveAnchor(a))
            if a.owner == run.nodes[node] && a.pending.is_some())
    }

    /// The source learned that nothing moved, and goes on.
    fn goes_on(&mut self) {
        if !self.runs_on.contains(&SOURCE) {
            self.runs_on.push(SOURCE);
        }
    }

    fn step(&mut self, run: &Run, actor: Actor, nth: usize) {
        match (actor, nth) {
            (Actor::Source, _) => {
                let answer = run.store.direct(Access::Write, &|tx| {
                    archives::handoff(tx, &self.requests.commit)
                });
                match answer.map(|answer| answer.outcome) {
                    Ok(ArchiveCommitOutcome::Committed) => self.is_committed = true,
                    _ => self.goes_on(),
                }
            }
            (Actor::GivesUp, _) if self.aborts => {
                let _ = run.store.direct(Access::Write, &|tx| {
                    operations::fail_migration(tx, &self.requests.migration, &self.requests.fail)
                });
            }
            (Actor::GivesUp, _) => {
                let answer = run.store.direct(Access::Write, &|tx| {
                    archives::abandon(tx, &self.requests.abandon)
                });
                if matches!(answer, Ok(ArchiveAbandonOutcome::Abandoned)) {
                    self.goes_on();
                }
            }
            (Actor::Target, 0) => {
                if self.is_pending_on(run, FIRST) && !self.is_fenced {
                    self.runs_on.push(FIRST);
                }
            }
            (Actor::Target, _) => {
                let accepted = self.confirm(
                    run,
                    FIRST,
                    1,
                    self.requests.commit.request.handoff.restore_operation_id,
                );
                // A confirm that comes with no run behind it is one that a node never sends; the
                // store is asked all the same, and has to refuse it once it took the attempt back.
                if accepted && !self.runs_on.contains(&FIRST) {
                    assert!(!self.is_fenced, "a fenced attempt was confirmed");
                    self.runs_on.push(FIRST);
                }
            }
            (Actor::Coordinator, 0) => {
                if !self.is_pending_on(run, FIRST) {
                    return;
                }
                if self.asks_first && self.runs_on.contains(&FIRST) {
                    // The node says that it runs: its own confirm settles it.
                    return;
                }
                self.is_fenced = true;
                let revert = json!({
                    "command": "revert",
                    "owner": key_json(&run.nodes[FIRST]),
                    "tenancy": "1",
                    "operation_id": self.requests.commit.request.handoff.restore_operation_id.to_string()
                });
                run.put(&self.sandbox, revert)
                    .unwrap()
                    .expect("the attempt is pending");
            }
            (Actor::Coordinator, 1) => {
                if !self.is_fenced {
                    return;
                }
                let mut bytes = *self.requests.migration.as_bytes();
                bytes[8] ^= 0x10;
                let operation = Uuid::from_bytes(bytes);
                let assign: HandoffAssignRequest = decode(json!({
                    "expect_tenancy": "1",
                    "target": key_json(&run.nodes[SECOND]),
                    "operation_id": operation.to_string(),
                    "lease_until": run.now() + 120_000
                }))
                .unwrap();
                run.store
                    .direct(Access::Write, &|tx| {
                        handoffs::assign(tx, &self.sandbox, &assign)
                    })
                    .expect("a second target is taken");
                self.second = Some(operation);
            }
            (Actor::Coordinator, _) => {
                let Some(operation) = self.second else { return };
                self.runs_on.push(SECOND);
                assert!(self.confirm(run, SECOND, 2, operation), "a proven run");
            }
        }
    }

    /// What has to be true after every step.
    fn check(&self, run: &Run) -> std::result::Result<(), String> {
        if self.runs_on.len() > 1 {
            return Err(format!("it runs on {:?}", self.runs_on));
        }
        if self.is_committed && self.runs_on.contains(&SOURCE) {
            return Err("the source goes on after its commit applied".to_owned());
        }
        match (run.anchor(&self.sandbox), self.runs_on.first()) {
            (Some(SandboxAnchor::ActiveAnchor(a)), Some(node)) if a.owner != run.nodes[*node] => {
                Err(format!(
                    "it runs on {node}, its owner is {}",
                    a.owner.node_id
                ))
            }
            (Some(SandboxAnchor::ArchivedAnchor(_)), Some(node)) => {
                Err(format!("it runs on {node}, and is archived"))
            }
            _ => Ok(()),
        }
    }
}

/// Every order of one handoff, and how often it ended on each node or stayed open. The first
/// broken rule ends the walk.
fn every_handoff(aborts: bool, asks_first: bool) -> std::result::Result<[usize; 4], String> {
    let mut run = open(1, &Servers::default()).unwrap();
    let mut ends = [0; 4];
    let mut broken = None;
    let orders = every_order(&STEPS, ORDERS, |order| {
        if broken.is_some() {
            return;
        }
        let sandbox = run.born(SOURCE).unwrap();
        let requests = run.handoff_requests(&sandbox, SOURCE, FIRST, 0).unwrap();
        let mut handoff = Handoff {
            sandbox,
            requests,
            aborts,
            asks_first,
            runs_on: Vec::new(),
            is_fenced: false,
            second: None,
            is_committed: false,
        };
        let mut done = [0; 4];
        for actor in order {
            handoff.step(&run, ACTORS[*actor], done[*actor]);
            done[*actor] += 1;
            if let Err(what) = handoff.check(&run) {
                let names: Vec<Actor> = order.iter().map(|actor| ACTORS[*actor]).collect();
                broken = Some(format!("{names:?}: {what}"));
                return;
            }
        }
        // Nobody's: the recovery is open, and the coordinator goes on with it.
        let end = handoff.runs_on.first().copied().unwrap_or(3);
        if end == 3 {
            let open = run
                .store
                .direct(Access::Read, &|tx| handoffs::get(tx, &handoff.sandbox));
            assert!(open.is_ok(), "{order:?}: nobody runs it, and nobody will");
        }
        ends[end] += 1;
    });
    assert_eq!(orders, Some(ORDERS));
    broken.map_or(Ok(ends), Err)
}

#[test]
fn every_order_of_a_handoff_leaves_one_run() {
    for aborts in [false, true] {
        let ends = every_handoff(aborts, true).unwrap();
        println!("{ORDERS} orders with an abort: {aborts}; ends {ends:?}");
        assert_eq!(ends.iter().sum::<usize>(), ORDERS);
        assert!(ends.iter().all(|count| *count > 0), "{ends:?}");
    }
}

/// A coordinator that takes an attempt back without asking its node is found.
#[test]
fn an_attempt_taken_back_from_a_node_that_runs_it_is_found() {
    let found = every_handoff(false, false).unwrap_err();
    assert!(found.contains("it runs on"), "{found}");
}
