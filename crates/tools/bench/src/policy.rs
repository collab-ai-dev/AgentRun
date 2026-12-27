//! `agentrun-bench-policy`: what a network policy costs the process that judges by it, by how many
//! names and addresses it selects and by threads.
//!
//! - `compile-N`: a document of N selectors in one rule, half of them names and half addresses,
//!   from its JSON to its canonical form and its digest, as a node and a worker do once for each
//!   document.
//! - `flow-N`: one connection that is allowed by its name and whose address no selector holds. A
//!   rule is searched, not walked.
//! - `flow-rules`: the same, where each selector is a rule of its own, as many as a document may
//!   have: every one is looked at.
//!
//! It prints one JSON report.

#![forbid(unsafe_code)]

use std::net::{IpAddr, Ipv4Addr};
use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_bench::head::Head;
use agentrun_bench::steps;
use agentrun_network_policy::{
    CanonicalPolicy, DomainName, Flow, FlowTransport, MAX_RULES, Verdict,
};
use clap::Parser;
use serde_json::{Value, json};

/// The flags.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-policy", version)]
struct Flags {
    #[command(flatten)]
    cells: steps::Cells,
}

/// An address that no document selects.
const ELSEWHERE: IpAddr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 7));

/// The `n`th selected address: no two beside each other, so that none are joined into one range.
fn address(n: usize) -> Ipv4Addr {
    Ipv4Addr::from(0x0b00_0000 + 2 * n as u32)
}

/// The `n`th selected name.
fn name(n: usize) -> String {
    format!("host-{n}.example.com")
}

/// A document that allows `selectors` names and addresses, in one rule for the names and one for
/// the addresses, or in a rule for each.
fn document(selectors: usize, apart: bool) -> Vec<u8> {
    let addresses = (0..selectors / 2).map(|n| json!(format!("{}/32", address(n))));
    let names = (0..selectors.div_ceil(2)).map(|n| json!(name(n)));
    let (addresses, names): (Vec<Value>, Vec<Value>) = (addresses.collect(), names.collect());
    let groups = |all: &[Value], key: &str| -> Vec<Value> {
        let size = if apart { 1 } else { all.len().max(1) };
        let rules = all.chunks(size);
        rules
            .map(|some| json!({"transport": "tcp", key: some, "ports": [{"first": 443, "last": 443}]}))
            .collect()
    };
    let rules = [groups(&addresses, "cidrs"), groups(&names, "domains")].concat();
    let allow = json!({"mode": "rules", "rules": rules});
    json!({"allow": allow, "deny": [], "audit": "none"})
        .to_string()
        .into_bytes()
}

/// What a case is made of.
struct Case {
    name: &'static str,
    selectors: usize,
    apart: bool,
}

const CASES: [Case; 5] = [
    Case {
        name: "1",
        selectors: 1,
        apart: false,
    },
    Case {
        name: "32",
        selectors: 32,
        apart: false,
    },
    Case {
        name: "5000",
        selectors: 5_000,
        apart: false,
    },
    Case {
        name: "16384",
        selectors: 16_384,
        apart: false,
    },
    Case {
        name: "rules",
        selectors: MAX_RULES,
        apart: true,
    },
];

const NAMES: [&str; 9] = [
    "compile-1",
    "compile-32",
    "compile-5000",
    "compile-16384",
    "flow-1",
    "flow-32",
    "flow-5000",
    "flow-16384",
    "flow-rules",
];

fn main() -> ExitCode {
    let flags = Flags::parse();
    let head = Head::open("policy", false);
    let mut made = Vec::new();
    for case in &CASES {
        let bytes = document(case.selectors, case.apart);
        let last = DomainName::parse(&name(case.selectors.div_ceil(2) - 1));
        let (Ok(policy), Ok(last)) = (CanonicalPolicy::from_json(&bytes), last) else {
            eprintln!(
                "agentrun-bench-policy: the document {} was refused",
                case.name
            );
            return ExitCode::FAILURE;
        };
        made.push((case.name, bytes, policy, last));
    }
    let cells = steps::cells(&flags.cells, &NAMES, |case, threads, time| {
        let (what, of) = case.split_once('-').unwrap_or((case, ""));
        let Some((_, bytes, policy, name)) = made.iter().find(|made| made.0 == of) else {
            return f64::NAN;
        };
        let flow = Flow::new(FlowTransport::Tcp(443), ELSEWHERE).with_verified_name(name);
        steps::repeat(
            threads,
            time,
            |_| (),
            |()| {
                if what == "compile" {
                    let _ = std::hint::black_box(CanonicalPolicy::from_json(bytes));
                } else {
                    let verdict = policy.judge_flow(std::hint::black_box(&flow));
                    debug_assert_eq!(verdict, Verdict::Allowed);
                    let _ = std::hint::black_box(verdict);
                }
            },
        )
    });
    steps::finish(head, &flags.cells, &cells)
}
