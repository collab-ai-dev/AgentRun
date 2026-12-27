//! What the callers of the bench do.

use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_cp_store::backend::Access;
use agentrun_cp_store::logic::{
    Limits, anchors, archives, condemnations, nodes, operations, templates, tenants, tenures,
};
use agentrun_identity::Uuid;
use agentrun_internal_api::models::{ReapLeaseClaim, WarmTemplateKind};

use super::bodies;
use super::cell::{Archived, Cell, now_ms};
use super::drive::Samples;
use crate::error::Result;

/// The objects of the archives [`one_archive`] commits in turn.
const SIZES: [(usize, &str); 4] = [
    (1, "archive of 1 object"),
    (30, "archive of 30 objects"),
    (200, "archive of 200 objects"),
    (1_000, "archive of 1,000 objects"),
];

/// Who holds the tenure of the bench's collection.
const COLLECTOR: &str = "bench";

/// A workload.
pub struct Case {
    pub name: &'static str,
    /// Its number of callers, where the flags do not say.
    pub callers: Option<usize>,
    /// What one caller repeats.
    pub step: fn(&Cell, usize, &mut Samples),
}

/// The cases, in the order they run in.
pub(crate) const ALL: &[Case] = &[
    Case {
        name: "anchor-read",
        callers: None,
        step: |cell, _, samples| read_anchor(cell, samples),
    },
    Case {
        name: "anchor-write",
        callers: None,
        step: |cell, _, samples| tell(samples, |samples| kill_unknown(cell, samples)),
    },
    Case {
        name: "life",
        callers: None,
        step: |cell, _, samples| tell(samples, |samples| live(cell, samples)),
    },
    Case {
        name: "archive-sizes",
        callers: None,
        step: |cell, _, samples| tell(samples, |samples| one_archive(cell, samples)),
    },
    Case {
        name: "template-read",
        callers: None,
        step: |cell, _, samples| read_template(cell, samples),
    },
    Case {
        name: "polls",
        callers: None,
        step: |cell, _, samples| poll(cell, samples),
    },
    Case {
        name: "collection",
        callers: Some(1),
        step: |cell, _, samples| tell(samples, |samples| collect(cell, samples)),
    },
    // Four callers write, sixteen read, ten poll and one collects.
    Case {
        name: "mixed",
        callers: Some(31),
        step: |cell, caller, samples| match caller {
            0..4 => tell(samples, |samples| live(cell, samples)),
            4..20 => read_anchor(cell, samples),
            20..30 => {
                poll(cell, samples);
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            _ => {
                tell(samples, |samples| collect(cell, samples));
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        },
    },
];

/// Counts a request that the bench could not build: a defect of the bench, and no call.
fn tell(samples: &mut Samples, step: impl FnOnce(&mut Samples) -> Result<()>) {
    if let Err(error) = step(samples) {
        samples.fail("a request", &error);
    }
}

/// One of `all`, another at each call.
fn one_of<T>(all: &[T]) -> Option<&T> {
    static TURN: AtomicU64 = AtomicU64::new(0);
    // A stride with no factor in common with the lengths in use visits every one.
    let turn = TURN.fetch_add(7_919, Ordering::Relaxed);
    let at = turn.checked_rem(all.len() as u64)?;
    all.get(usize::try_from(at).ok()?)
}

fn read_anchor(cell: &Cell, samples: &mut Samples) {
    if let Some(sandbox) = one_of(&cell.active) {
        samples.call(cell, "read of an anchor", Access::Read, |tx| {
            anchors::get(tx, sandbox)
        });
    }
}

fn kill_unknown(cell: &Cell, samples: &mut Samples) -> Result<()> {
    let sandbox = cell.sandbox().to_string();
    let kill = bodies::kill(None, Uuid::now_v7())?;
    samples.call(cell, "tombstone", Access::Write, |tx| {
        anchors::put(tx, &sandbox, &kill)
    });
    Ok(())
}

/// A sandbox is paused, resumed on another node, and killed.
fn live(cell: &Cell, samples: &mut Samples) -> Result<()> {
    let one = cell.archived(cell.objects, true)?;
    let Archived {
        sandbox, commit, ..
    } = &one;
    if let Some(operation) = commit.commit.operation_id {
        let pause = bodies::pause(&cell.tenant.to_string(), sandbox, operation, now_ms())?;
        samples.call(cell, "pause", Access::Write, |tx| {
            operations::create(
                tx,
                &pause,
                &Limits {
                    max_open_operations: i64::MAX,
                    ..Limits::default()
                },
            )
        });
    }
    samples.call(cell, "archive", Access::Write, |tx| {
        archives::commit(tx, commit)
    });
    let mut commands = [
        ("resume", &one.resume),
        ("confirm", &one.confirm),
        ("kill", &one.kill),
    ];
    if cell.broken {
        commands.swap(0, 1);
    }
    for (call, command) in commands {
        samples.call(cell, call, Access::Write, |tx| {
            anchors::put(tx, sandbox, command)
        });
    }
    Ok(())
}

fn one_archive(cell: &Cell, samples: &mut Samples) -> Result<()> {
    if let Some((objects, call)) = one_of(&SIZES) {
        let one = cell.archived(*objects, false)?;
        samples.call(cell, call, Access::Write, |tx| {
            archives::commit(tx, &one.commit)
        });
    }
    Ok(())
}

fn read_template(cell: &Cell, samples: &mut Samples) {
    let owner = cell.tenant.to_string();
    if let Some(name) = one_of(&cell.templates) {
        samples.call(cell, "read of a template", Access::Read, |tx| {
            templates::read(
                tx,
                Some(&owner),
                &owner,
                name,
                None,
                WarmTemplateKind::Latest,
            )
        });
    }
}

/// What an API server and a worker ask for all the time, when nothing has changed.
fn poll(cell: &Cell, samples: &mut Samples) {
    samples.call(cell, "place of the policies", Access::Read, |tx| {
        tenants::revision(tx)
    });
    samples.call(cell, "watch of the nodes", Access::Read, |tx| {
        nodes::watch(tx, &cell.mark, 256)
    });
    samples.call(cell, "open operations", Access::Read, |tx| {
        operations::pending(tx, &[], 0, 64)
    });
}

/// A round of collection over objects no record names: the nodes claim half of them.
fn collect(cell: &Cell, samples: &mut Samples) -> Result<()> {
    let claim = ReapLeaseClaim::new(COLLECTOR.to_owned(), 300);
    let lease = samples.call(cell, "tenure", Access::Write, |tx| {
        tenures::claim(tx, "collector:o1", &claim)
    });
    let Some(lease) = lease else {
        return Ok(());
    };
    let run = Uuid::now_v7();
    let names: Vec<String> = (0..cell.candidates)
        .map(|n| bodies::object(&format!("{run}-{n}")))
        .collect();
    let round = bodies::collection(COLLECTOR, lease.fence, &names, &cell.nodes, now_ms())?;
    let recorded = samples.call(cell, "condemnation", Access::Write, |tx| {
        condemnations::record(tx, "o1", &round.record).map(|c| c.condemnation_id)
    });
    let Some(id) = recorded.and_then(|id| i64::try_from(id).ok()) else {
        return Ok(());
    };
    samples.call(cell, "decision", Access::Write, |tx| {
        condemnations::decide(tx, "o1", id, &round.decision).map(drop)
    });
    samples.call(cell, "purge", Access::Write, |tx| {
        condemnations::purge(tx, "o1", id, &round.purge).map(drop)
    });
    Ok(())
}
