//! `r1.measure.disk-versions`: what disk versions cost a real guest, by
//! `agentrun-bench-disk-versions`: how long a take holds the guest still, on a standalone node,
//! and what a start from a version and the upload of one take, on a cell of one node with an
//! origin.
//!
//! A run says what it measured and judges no figure. What must hold is that no take was refused
//! and that each clone has the mark of its version; that the host was busy is told and is no
//! failure here.
//!
//! A node sells the whole size of each disk, so the directory of the run needs 40 GiB free, of
//! which the default flags write less than 2.
//!
//! Environment, defaults in brackets:
//!
//! - `AGENTRUN_ACCEPTANCE_VERSIONS_IO`, `…_VERSIONS_START`: the flags of the two parts, separated
//!   by spaces [one short round; two creates of each arm]; `none` leaves the part out;
//! - `…_VERSIONS_REPORT`: the directory of the two reports [the logs directory];
//! - `AGENTRUN_ACCEPTANCE_GUEST_PROGRAM`: `agentrun-bench-guest`, built for the guest.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::node::{Node, TEMPLATE, TENANT_TOKEN};
use crate::runner::Outcome;
use crate::steps::Ctx;

const BENCH: &str = env!("CARGO_BIN_EXE_agentrun-bench-disk-versions");
/// A round of each arm for a few seconds.
const IO: &str =
    "--data-disk-gib 1 --rounds 1 --seconds 5 --file-mib 128 --every-secs 1 --disks none,data,both";
/// Two creates of each arm, and versions of a few MiB.
const START: &str =
    "--data-disk-gib 1 --creates 2 --root --durable --content-mib 128 --change-mib 16";

fn flags(name: &str, default: &str) -> Option<Vec<String>> {
    let text = std::env::var(format!("AGENTRUN_ACCEPTANCE_VERSIONS_{name}"));
    let text = text.unwrap_or_else(|_| default.to_owned());
    (text.trim() != "none").then(|| text.split_whitespace().map(str::to_owned).collect())
}

/// Runs one part of the bench at `api`.
fn bench(
    part: &str,
    flags: &[String],
    api: SocketAddr,
    token: &Path,
    template: &str,
    reports: &Path,
) -> Outcome {
    let backend = format!("{:?}", crate::real::backend()).to_lowercase();
    let report = reports.join(format!("disk-versions-{part}-{backend}.json"));
    let _ = std::fs::remove_file(&report);
    let status = Command::new(BENCH)
        .arg(part)
        .args(flags)
        .args(["--endpoint", &format!("http://{api}")])
        .args(["--template", template])
        .arg("--token-file")
        .arg(token)
        .arg("--guest-program")
        .arg(crate::isolation::program()?)
        .arg("--output")
        .arg(&report)
        .status()
        .ctx("run the bench")?;
    // Sound, or unsound with the reason in the report; anything else wrote none.
    ensure!(
        matches!(status.code(), Some(0 | 1)),
        "{part}: the bench ended with {status}: its own words are above"
    );
    let told = std::fs::read(&report).ctx("the bench's report")?;
    let told: serde_json::Value = serde_json::from_slice(&told).ctx("the bench's report")?;
    eprintln!("the report of {part}: {}", report.display());
    let unsound: Vec<&str> = (told["unsound"].as_array().into_iter().flatten())
        .filter_map(serde_json::Value::as_str)
        .filter(|why| !why.starts_with("the host was busy"))
        .collect();
    ensure!(unsound.is_empty(), "{part}: {}", unsound.join("; "));
    Ok(())
}

pub fn measure_disk_versions() -> Outcome {
    crate::real::needs_real("it measures how long a guest is held still")?;
    let reports = match std::env::var_os("AGENTRUN_ACCEPTANCE_VERSIONS_REPORT") {
        Some(path) => PathBuf::from(path),
        None => crate::real::kit()?.logs.clone(),
    };
    if let Some(flags) = flags("IO", IO) {
        let node = Node::standalone("node-a")?;
        let token = node.root.join("bench-token");
        std::fs::write(&token, TENANT_TOKEN).ctx("the bench's token")?;
        bench("io", &flags, node.api, &token, TEMPLATE, &reports)?;
    }
    if let Some(flags) = flags("START", START) {
        let cell = Cell::new(&CellSetup::default())?;
        let root = &crate::real::kit()?.root_manifest;
        cell.register_root_template("base", root, None)?;
        let token = cell.root.join("s").join("acme");
        let api = cell.replicas[0].address;
        bench("start", &flags, api, &token, "base", &reports)?;
    }
    Ok(())
}
