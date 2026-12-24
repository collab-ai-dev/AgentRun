//! The JSON record with the host's facts that each bench of the public path prints.

use agentrun_bench::host::{Host, command_output};
use serde::Serialize;

/// The version of the records; results of two versions are not compared.
const SCHEMA: u32 = 1;

/// The record a bench prints.
#[derive(Debug, Serialize)]
struct Record<'a, C: Serialize> {
    schema: u32,
    bench: &'static str,
    commit: Option<String>,
    build: &'static str,
    command: Vec<String>,
    host: Host,
    cells: &'a [C],
}

/// Prints the record of `bench`.
pub fn print<C: Serialize>(bench: &'static str, cells: &[C]) -> serde_json::Result<()> {
    let record = Record {
        schema: SCHEMA,
        bench,
        commit: command_output("git", &["rev-parse", "--short=12", "HEAD"]),
        build: if cfg!(debug_assertions) {
            "debug"
        } else {
            "optimised"
        },
        command: std::env::args().collect(),
        host: Host::read(false),
        cells,
    };
    println!("{}", serde_json::to_string_pretty(&record)?);
    Ok(())
}
