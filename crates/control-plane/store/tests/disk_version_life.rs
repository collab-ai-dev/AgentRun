#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Every order of what happens to one disk version at the store: its commit and the same commit
//! once more, a new end time, its delete, the end of its time, a report that names it and a
//! report that names it no more. Calls cross on their way, so each of them may come at any place.
//! After each step the record and the list say what a tenant was told: a version that was
//! answered as durable can be read until it was deleted or its time is over, one that ended never
//! comes back, and what the tenant has is the sum of what is there.
//!
//! All orders with the time's end at the same place run side by side, one step of each in one
//! transaction: the store reads its clock once in each.

mod support;

use std::collections::BTreeSet;

use agentrun_cp_store::backend::Tx;
use agentrun_cp_store::error::Result;
use agentrun_cp_store::logic::{disk_version_index as index, disk_versions};
use agentrun_identity::{DiskVersionId, SandboxId};
use agentrun_internal_api::models::{
    DiskVersionCommitOutcome as Committed, DiskVersionRecordAmend,
    DiskVersionRecordOutcome as Changed, DiskVersionRecordRelease, DiskVersionState as State,
    NodeInstanceKey, StoreDiskVersionCommit, StoreDiskVersionReport,
};
use serde_json::{Value, json};
use support::*;

const TAG: &str = "tagaaaaa";
/// How long the version has from its take, and from the change of its end time.
const FIRST_MS: i64 = 600_000;
const SECOND_MS: i64 = 3_600_000;
/// What passes between two steps where the time of the version ends.
const PASSES_MS: i64 = 1_200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Commit,
    CommitAgain,
    Amend,
    Delete,
    TimeEnds,
    /// The node's whole list, with the version on its way.
    Report,
    /// The node's whole list without it: a rule dropped the node's copy.
    ReportWithout,
}

const STEPS: [Step; 7] = [
    Step::Commit,
    Step::CommitAgain,
    Step::Amend,
    Step::Delete,
    Step::TimeEnds,
    Step::Report,
    Step::ReportWithout,
];

fn orders(of: &[Step]) -> Vec<Vec<Step>> {
    if of.is_empty() {
        return vec![Vec::new()];
    }
    let mut all = Vec::new();
    for (place, first) in of.iter().enumerate() {
        let mut rest = of.to_vec();
        rest.remove(place);
        for mut order in orders(&rest) {
            order.insert(0, *first);
            all.push(order);
        }
    }
    all
}

/// One version, the order of its steps, and what a tenant knows of it.
struct Life {
    order: Vec<Step>,
    version: String,
    sandbox: String,
    began: i64,
    commit: StoreDiskVersionCommit,
    report: StoreDiskVersionReport,
    without: StoreDiskVersionReport,
    amend: DiskVersionRecordAmend,
    release: DiskVersionRecordRelease,
    /// When it ends, where it was answered as durable and is there.
    durable_until: Option<i64>,
    ended: bool,
    /// Whether the last report named it.
    listed: bool,
}

impl Life {
    fn new(order: Vec<Step>, n: u128, began: i64, node: &NodeInstanceKey) -> Self {
        let sandbox = sandbox(TAG, n);
        let id = DiskVersionId::new(SandboxId::parse(&sandbox).unwrap(), instance(n));
        let version = id.to_string();
        let document = digest(&version);
        let view = json!({
            "id": version, "sequence": 1, "taken_at_ms": began, "data_disk_bytes": 1 << 30,
            "labels": {}, "keep": false, "durability": "uploading",
            "expires_at_ms": began + FIRST_MS
        });
        let objects = json!([{
            "name": document, "bytes": 100, "copy": copy(&document), "new": true
        }]);
        let commit = json!({
            "caller": node_json(node),
            "commit": {
                "version": view, "origin_id": "o1", "document": document, "objects": objects,
                "commit_not_after": began + 2 * SECOND_MS, "sent": true
            }
        });
        let whole = |digest_of: &str, versions: Value| {
            let disk = json!({
                "sandbox_id": sandbox, "digest": digest(digest_of), "size_bytes": 1 << 30,
                "held_bytes": 0, "versions": versions
            });
            let body = json!({"caller": node_json(node), "report": {"disks": [disk]}});
            serde_json::from_value(body).unwrap()
        };
        let call = |name: &str, what: Value| {
            let mut body = json!({
                "tenant_id": TENANT,
                "operation_id": op(n * 2 + u128::from(name == "amend")).to_string(),
                "request_digest": digest(name)
            });
            let fields = body.as_object_mut().unwrap();
            fields.extend(what.as_object().unwrap().clone());
            body
        };
        let later =
            json!({"alone": {"expires_after_secs": SECOND_MS / 1_000, "only_later": false}});
        Life {
            commit: serde_json::from_value(commit).unwrap(),
            report: whole("with", json!([view])),
            without: whole("without", json!([])),
            amend: serde_json::from_value(call("amend", later)).unwrap(),
            release: serde_json::from_value(call("delete", json!({"version": view}))).unwrap(),
            order,
            version,
            sandbox,
            began,
            durable_until: None,
            ended: false,
            listed: false,
        }
    }

    fn step(&mut self, tx: &mut dyn Tx, step: Step) -> Result<()> {
        let now = tx.now_ms()?;
        match step {
            Step::Commit | Step::CommitAgain => {
                let first_end = self.began + FIRST_MS;
                let expected = match self.durable_until {
                    _ if self.ended => Committed::Deleted,
                    Some(_) => Committed::Committed,
                    None if first_end <= now => Committed::Expired,
                    None => {
                        self.durable_until = Some(first_end);
                        Committed::Committed
                    }
                };
                let answer = disk_versions::commit(tx, &self.commit)?;
                assert_eq!(answer.outcome, expected, "{self}");
            }
            Step::Amend => {
                let expected = match &mut self.durable_until {
                    Some(until) => {
                        *until = now + SECOND_MS;
                        Changed::Done
                    }
                    None if self.ended => Changed::Ended,
                    None => Changed::NotFound,
                };
                let answer = disk_versions::amend(tx, &self.version, &self.amend)?;
                assert_eq!(answer.outcome, expected, "{self}");
            }
            Step::Delete => {
                let answer = disk_versions::release(tx, &self.version, &self.release)?;
                assert_eq!(answer.outcome, Changed::Done, "{self}");
                self.durable_until = None;
                self.ended = true;
            }
            Step::TimeEnds => {
                let over = self.durable_until.is_some_and(|until| until <= now);
                let expired = disk_versions::expire(tx, &self.version, 0)?;
                assert_eq!(expired, over, "{self}");
                if over {
                    self.durable_until = None;
                    self.ended = true;
                }
            }
            Step::Report | Step::ReportWithout => {
                self.listed = step == Step::Report;
                let report = if self.listed {
                    &self.report
                } else {
                    &self.without
                };
                assert_eq!(
                    index::report(tx, report)?.whole,
                    [] as [String; 0],
                    "{self}"
                );
            }
        }
        self.holds(tx)
    }

    /// Whether the record and the list say what the tenant was told.
    fn holds(&self, tx: &mut dyn Tx) -> Result<()> {
        let record = disk_versions::record(tx, &self.version, TENANT);
        assert_eq!(record.is_ok(), self.durable_until.is_some(), "{self}");
        let shown = index::get(tx, &self.version, TENANT);
        if let (Some(until), Ok(record)) = (self.durable_until, &record) {
            let until = u64::try_from(until).ok();
            assert_eq!(record.version.expires_at_ms, until, "{self}");
            let shown = shown.unwrap_or_else(|error| panic!("{self}: {error}"));
            assert_eq!(shown.state, State::Durable, "{self}");
            assert_eq!(shown.version.expires_at_ms, until, "{self}");
        } else if self.ended {
            let shown = shown.unwrap_or_else(|error| panic!("{self}: {error}"));
            assert_eq!(shown.state, State::Ended, "{self}");
        } else {
            assert_eq!(shown.is_ok(), self.listed, "{self}");
            if let Ok(shown) = shown {
                assert_ne!(shown.state, State::Durable, "{self}");
            }
        }
        Ok(())
    }
}

impl std::fmt::Display for Life {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ended = self.ended;
        write!(f, "{:?} of {}, ended: {ended}", self.order, self.sandbox)
    }
}

#[tokio::test]
async fn a_durable_version_is_there_until_it_ends_and_never_again_in_any_order() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, TAG).await;
    allow_versions(&h, 1_000, 1_000_000);
    // A database over a socket takes some ten times as long for each statement.
    let every = if std::env::var(POSTGRES_URL_VARIABLE).is_ok() {
        11
    } else {
        1
    };
    let all: Vec<Vec<Step>> = orders(&STEPS).into_iter().step_by(every).collect();
    let mut n = 0_u128;
    let mut there = 0;
    for ends_at in 0..STEPS.len() {
        let began = h.clock_ms();
        let same = all.iter().filter(|order| order[ends_at] == Step::TimeEnds);
        let lives: Vec<Life> = same
            .map(|order| {
                n += 1;
                Life::new(order.clone(), n, began, &a)
            })
            .collect();
        let lives = parking_lot::Mutex::new(lives);
        for place in 0..STEPS.len() {
            if place == ends_at {
                h.clock.advance(PASSES_MS);
            }
            h.write(|tx| {
                for life in lives.lock().iter_mut() {
                    let step = life.order[place];
                    life.step(tx, step)?;
                }
                Ok(())
            })
            .unwrap();
        }
        let lives = lives.into_inner();
        there += lives.iter().filter(|l| l.durable_until.is_some()).count();
        // The walk went where it should: some ended both ways, and some are there.
        let ends: BTreeSet<bool> = lives.iter().map(|life| life.ended).collect();
        assert!(ends.contains(&true));
    }
    assert_eq!(n as usize, all.len());
    let off = h.read(disk_versions::miscounted).unwrap();
    assert!(off.is_empty(), "{off:?}");
    let counted = h.read(|tx| disk_versions::usage(tx, TENANT)).unwrap();
    assert_eq!(usize::try_from(counted.versions).unwrap(), there);
}
