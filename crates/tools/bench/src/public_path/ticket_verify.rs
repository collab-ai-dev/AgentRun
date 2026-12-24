//! `agentrun-bench-ticket-verify`: what one offline check of a data-plane ticket costs, by threads.
//!
//! - `full`: the whole check of one token, signature included.
//! - `remembered`: 1,024 tokens that all fit into the verifier's table; each thread walks them
//!   from a start of its own.
//! - `one`: one remembered token on every thread.
//! - `forgotten`: 16,384 tokens, four times the table's places: every check misses, checks the
//!   signature and pushes another token out.
//! - `full-cycled`: the whole check over the same 16,384 tokens; the difference to `forgotten` is
//!   what the table costs when it never helps.
//!
//! It prints one JSON report.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_bench::head::Head;
use agentrun_bench::steps;
use agentrun_identity::{NodeTag, SandboxId, TenantId};
use agentrun_ticket::{KeyId, KeySet, OfflineVerifier, TicketIssuer};
use clap::Parser;

const NOW: i64 = 1_800_000_000;
const MANY: usize = 16_384;
const FITTING: usize = 1_024;
/// The places of the verifier's table: as many tokens fill it.
const PLACES: usize = 4_096;

/// The flags.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-ticket-verify", version)]
struct Flags {
    #[command(flatten)]
    cells: steps::Cells,
}

fn tokens(issuer: &TicketIssuer) -> Option<Vec<String>> {
    let tenant = TenantId::parse("t0a1b2c3").ok()?;
    let tag = NodeTag::parse("node0001").ok()?;
    (0..MANY)
        .map(|n| {
            let sandbox = SandboxId::new(tenant, u128::try_from(n).ok()?, tag);
            let ticket = issuer.issue_ingress(sandbox, 8080, Some(3_600), NOW).ok()?;
            Some(ticket.into_token())
        })
        .collect()
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    let head = Head::open("ticket-verify", false);
    let Ok(kid) = KeyId::parse("k1") else {
        return ExitCode::FAILURE;
    };
    let issuer = TicketIssuer::new(kid, &[7; 32]);
    let (Some(tokens), Ok(keys)) = (tokens(&issuer), KeySet::new([issuer.issuer_key()])) else {
        eprintln!("agentrun-bench-ticket-verify: the tickets could not be made");
        return ExitCode::FAILURE;
    };
    let cells = steps::cells(
        &flags.cells,
        &["full", "remembered", "one", "forgotten", "full-cycled"],
        |case, threads, time| {
            let verifier = OfflineVerifier::new(keys.clone(), 30);
            let set = match case {
                "full" | "one" => &tokens[..1],
                "remembered" => &tokens[..FITTING],
                _ => &tokens[..],
            };
            let table = matches!(case, "remembered" | "one" | "forgotten");
            if table {
                for token in set.iter().take(PLACES) {
                    let _ = verifier.verify(token, NOW);
                }
            }
            steps::repeat(
                threads,
                time,
                |thread| thread * 257,
                |at| {
                    *at = (*at + 1) % set.len();
                    let checked = if table {
                        verifier.verify(&set[*at], NOW)
                    } else {
                        verifier.verify_uncached(&set[*at], NOW)
                    };
                    debug_assert!(checked.is_ok());
                    let _ = std::hint::black_box(checked);
                },
            )
        },
    );
    steps::finish(head, &flags.cells, &cells)
}
