//! `agentrun-bench-credential-lookup`: what an API server spends to find who a bearer token or an
//! E2B key names, by how many it holds and by threads.
//!
//! - `ten`: a keyring of 10 credentials; each lookup finds one.
//! - `ten-thousand`: one of 10,000. A lookup is one digest and one table read, so it may take at
//!   most twice as long as `ten`.
//! - `unknown`: a token of nobody, asked of 10,000.
//!
//! It prints one JSON report.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_bench::head::Head;
use agentrun_bench::steps;
use agentrun_cp_api::keyring::{Credential, Keyring};
use agentrun_identity::TenantId;
use clap::Parser;

const FEW: usize = 10;
const MANY: usize = 10_000;

/// The flags.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-credential-lookup", version)]
struct Flags {
    #[command(flatten)]
    cells: steps::Cells,
}

fn token(n: usize) -> String {
    format!("e2b_{n:040x}")
}

fn keyring(credentials: usize) -> Option<Keyring> {
    let mut keyring = Keyring::new();
    for n in 0..credentials {
        let tenant = TenantId::parse(&format!("t{n:07x}")).ok()?;
        keyring
            .insert(token(n).as_bytes(), Credential::E2bKey { tenant, epoch: 1 })
            .ok()?;
    }
    Some(keyring)
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    let head = Head::open("credential-lookup", false);
    let (Some(few), Some(many)) = (keyring(FEW), keyring(MANY)) else {
        eprintln!("agentrun-bench-credential-lookup: the keyrings could not be made");
        return ExitCode::FAILURE;
    };
    let cells = steps::cells(
        &flags.cells,
        &["ten", "ten-thousand", "unknown"],
        |case, threads, time| {
            let (keyring, first, asked) = match case {
                "ten" => (&few, 0, FEW),
                "ten-thousand" => (&many, 0, MANY),
                _ => (&many, MANY, MANY),
            };
            let tokens: Vec<String> = (first..first + asked).map(token).collect();
            steps::repeat(
                threads,
                time,
                |thread| thread * 257 % asked,
                |at| {
                    *at = (*at + 1) % asked;
                    let found = keyring.place(tokens[*at].as_bytes());
                    debug_assert_eq!(found.is_some(), first == 0);
                    let _ = std::hint::black_box(found);
                },
            )
        },
    );
    steps::finish(head, &flags.cells, &cells)
}
