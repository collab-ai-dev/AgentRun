//! `agentrun-bench-admission`: what one relay's place in a replica costs, taken and given back, by
//! threads.
//!
//! - `replica`: one semaphore, the bound of the replica alone.
//! - `many`: 1,024 sandboxes of 64 tenants; each thread walks them from a start of its own.
//! - `tenant`: 1,024 sandboxes of one tenant.
//! - `one`: one sandbox on every thread.
//!
//! It prints one JSON record.

#![forbid(unsafe_code)]

use std::process::ExitCode;
use std::sync::Arc;

use agentrun_allocator as _;
use agentrun_dp_ingress::{Admission, AdmissionBounds};
use agentrun_identity::{NodeTag, SandboxId, TenantId};
use clap::Parser;
use tokio::sync::Semaphore;

mod record;
mod steps;

const RELAYS: usize = 16_384;
const SANDBOXES: usize = 1_024;

/// The flags.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-admission", version)]
struct Flags {
    #[command(flatten)]
    cells: steps::Cells,
}

fn sandboxes(tenants: usize) -> Option<Vec<SandboxId>> {
    let tag = NodeTag::parse("node0001").ok()?;
    (0..SANDBOXES)
        .map(|n| {
            let tenant = TenantId::parse(&format!("t0a1b2{:02x}", n % tenants)).ok()?;
            Some(SandboxId::new(tenant, u128::try_from(n).ok()?, tag))
        })
        .collect()
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    let (Some(many), Some(tenant)) = (sandboxes(64), sandboxes(1)) else {
        eprintln!("agentrun-bench-admission: the sandboxes could not be named");
        return ExitCode::FAILURE;
    };
    let cells = steps::cells(
        &flags.cells,
        &["replica", "many", "tenant", "one"],
        |case, threads, time| {
            let start = |thread| thread * 257;
            if case == "replica" {
                let places = Arc::new(Semaphore::new(RELAYS));
                return steps::repeat(threads, time, start, |_| {
                    let _ = std::hint::black_box(Arc::clone(&places).try_acquire_owned());
                });
            }
            let admission = Admission::new(AdmissionBounds {
                relays: RELAYS,
                share_from: RELAYS / 2,
                tenant_share: RELAYS / 4,
                sandbox: SANDBOXES,
            });
            let set = match case {
                "many" => &many[..],
                "tenant" => &tenant[..],
                _ => &tenant[..1],
            };
            steps::repeat(threads, time, start, |at| {
                *at = (*at + 1) % set.len();
                let _ = std::hint::black_box(admission.admit(set[*at]));
            })
        },
    );
    match record::print("admission", &cells) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("agentrun-bench-admission: {error}");
            ExitCode::FAILURE
        }
    }
}
