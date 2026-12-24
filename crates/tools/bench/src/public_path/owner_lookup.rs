//! `agentrun-bench-owner-lookup`: what the public ingress pays to find the owner of a sandbox, with
//! no network: the caches and the node table alone, by threads.
//!
//! 65,536 sandboxes on 64 nodes, one in 10 moved to another node and one in 100 deleted. `settled`
//! looks up sandboxes of a cell where none moved, `born` those that stayed on the node they were
//! born on in the mixed cell, and `moved` a mix of all three. It prints one JSON record. An API
//! server that is asked during a cell ends the bench: the cell would have measured that.

#![forbid(unsafe_code)]

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use agentrun_allocator as _;
use agentrun_dp_ingress::{
    ApiError, Attempts, Candidate, ControlPlane, LookupSettings, OwnerLookup, TableAnswer,
};
use agentrun_identity::{NodeTag, RequestId, SandboxId, TenantId};
use agentrun_internal_api::models::{
    DataPlaneNode, DataPlaneNodeTable, DataPlaneOwner, InternalErrorCode,
};
use clap::Parser;

mod record;
mod steps;

const NODES: u64 = 64;
const SANDBOXES: u64 = 65_536;

/// The flags.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-owner-lookup", version)]
struct Flags {
    #[command(flatten)]
    cells: steps::Cells,
}

/// The control plane's answers, from the numbers alone.
#[derive(Debug, Default)]
struct Double {
    asked: AtomicU64,
}

fn number(sandbox: &SandboxId) -> u64 {
    let binary = sandbox.to_binary();
    binary[8..16]
        .iter()
        .fold(0, |number, byte| (number << 8) | u64::from(*byte))
}

fn origin(node: u64) -> String {
    format!("https://10.0.0.{}:8443", node % NODES)
}

fn tag(node: u64) -> Option<NodeTag> {
    NodeTag::parse(&format!("node{:04}", node % NODES)).ok()
}

impl ControlPlane for Double {
    fn endpoints(&self) -> usize {
        1
    }

    async fn node_table(&self, _passed: &[usize]) -> Result<TableAnswer, ApiError> {
        let nodes = (0..NODES)
            .filter_map(|node| Some(DataPlaneNode::new(tag(node)?.to_string(), origin(node))))
            .collect();
        Ok(TableAnswer {
            table: DataPlaneNodeTable::new(nodes),
            endpoint: 0,
        })
    }

    async fn owner(
        &self,
        sandbox: &SandboxId,
        _not_here: &[NodeTag],
        _request_id: Option<RequestId>,
    ) -> Result<DataPlaneOwner, ApiError> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        let number = number(sandbox);
        if number.is_multiple_of(100) {
            return Err(ApiError::refused(InternalErrorCode::Gone, 410, None));
        }
        Ok(DataPlaneOwner::new(sandbox.to_string(), origin(number + 1)))
    }
}

/// The result of a lookup that never waits.
fn now<T>(lookup: impl Future<Output = T>) -> Option<T> {
    match std::pin::pin!(lookup).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(result) => Some(result),
        Poll::Pending => None,
    }
}

fn cell(sandboxes: &[SandboxId], moved: bool) -> Option<(Arc<Double>, OwnerLookup<Double>)> {
    let double = Arc::new(Double::default());
    let lookup = OwnerLookup::new(
        Arc::clone(&double),
        LookupSettings {
            route_cache_entries: 65_536,
            refresh_period: Duration::from_secs(3_600),
            unknown_tag_refresh: Duration::from_secs(1),
        },
        None,
    );
    now(lookup.refresh())?.ok()?;
    if moved {
        for sandbox in sandboxes {
            let number = number(sandbox);
            if number.is_multiple_of(10) {
                let mut attempts = Attempts::default();
                attempts.not_here(&Arc::from(origin(number)));
                now(lookup.next(sandbox, &attempts))?;
            }
        }
    }
    double.asked.store(0, Ordering::Relaxed);
    Some((double, lookup))
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    let Ok(tenant) = TenantId::parse("t0a1b2c3") else {
        return ExitCode::FAILURE;
    };
    let sandboxes: Vec<SandboxId> = (0..SANDBOXES)
        .filter_map(|n| Some(SandboxId::new(tenant, u128::from(n), tag(n)?)))
        .collect();
    let stayed: Vec<SandboxId> = sandboxes
        .iter()
        .filter(|sandbox| !number(sandbox).is_multiple_of(10))
        .copied()
        .collect();
    let mut failed = false;
    let cells = steps::cells(
        &flags.cells,
        &["settled", "born", "moved"],
        |case, threads, time| {
            // A fresh cell each time: a deleted sandbox is remembered for a minute only.
            let Some((double, lookup)) = cell(&sandboxes, case != "settled") else {
                failed = true;
                return f64::NAN;
            };
            let asked = match case {
                "born" => stayed.as_slice(),
                _ => sandboxes.as_slice(),
            };
            let ns = steps::repeat(
                threads,
                time,
                |thread| thread * 1_021,
                |at| {
                    // A step that shares no factor with the number of sandboxes: every one is
                    // visited, in no order the caches were filled in.
                    *at = (*at + 7_919) % asked.len();
                    let candidate = now(lookup.next(&asked[*at], &Attempts::default()));
                    debug_assert!(matches!(
                        candidate,
                        Some(Candidate::Owner { .. } | Candidate::Refuse { .. })
                    ));
                    std::hint::black_box(candidate);
                },
            );
            failed |= double.asked.load(Ordering::Relaxed) != 0;
            ns
        },
    );
    if failed {
        eprintln!("agentrun-bench-owner-lookup: an API server was asked during a cell");
        return ExitCode::FAILURE;
    }
    match record::print("owner-lookup", &cells) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("agentrun-bench-owner-lookup: {error}");
            ExitCode::FAILURE
        }
    }
}
