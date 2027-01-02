//! The acceptance scenarios on this host: the real processes' code composed in this process
//! (the node daemon's control and network processes over the simulated backend; the control
//! store, API servers, admin worker, collector and public ingress of a cell) with the SDK and
//! the CLI as the clients, and the guests' workload behind the simulated backend's agent port.
//! With `--backend firecracker` or `--backend cloud-hypervisor` the nodes are the node daemon's
//! processes over that backend instead, with real guests ([`real`]).
//!
//! Every scenario of the acceptance list either runs here (pass or fail) or is reported as
//! needing a Linux/KVM host with the reason a mock would test nothing of ours. A scenario that
//! fails because a feature is missing fails. The runner writes a scoreboard of every one.

#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

mod appimages;
mod burst;
mod cell;
mod churn;
mod cli;
mod cold;
mod confined;
mod density;
mod devicelost;
mod devicestart;
mod dirty;
mod diskversions;
mod epoch;
mod facade;
mod fixtures;
mod forkpeer;
mod fullmoves;
mod further;
mod givesback;
mod greetings;
mod guest;
mod health;
mod hooks;
mod hung;
mod images;
mod isolation;
mod kills;
mod levels;
mod link;
mod livemounts;
mod mountruns;
mod netstates;
mod node;
mod nodevices;
mod origintrouble;
mod outage;
mod overlays;
mod paged;
mod partial;
mod ports;
mod pressure;
mod primed;
mod protection;
mod public;
mod published;
mod r1;
mod r2;
mod raw;
mod readrecord;
mod real;
mod recorded;
mod rest;
mod restorereads;
mod retired;
mod runner;
mod sdksuite;
mod selfcheck;
mod slot;
mod starts;
mod steps;
mod stopped;
mod toolkits;
mod trims;
mod versioncost;
mod virtiofs;
mod ways;

/// With `AGENTRUN_ACCEPTANCE_LOG` set (an env filter such as `info`), every process's log goes
/// to the file beside the scoreboard.
fn logs() {
    let Ok(filter) = std::env::var("AGENTRUN_ACCEPTANCE_LOG") else {
        return;
    };
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("acceptance.log");
    let Ok(file) = std::fs::File::create(&path) else {
        return;
    };
    let file = std::sync::Arc::new(file);
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(filter))
        .with_writer(move || LogFile(std::sync::Arc::clone(&file)))
        .with_ansi(false)
        .with_thread_names(true)
        .try_init();
}

/// The shared log file; each write is one call on the file.
struct LogFile(std::sync::Arc<std::fs::File>);

impl std::io::Write for LogFile {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        (&*self.0).write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        (&*self.0).flush()
    }
}

fn main() {
    // A child v05.partial-writes started for one engine step runs it and ends.
    if let Some(code) = partial::engine::step_from_env() {
        std::process::exit(code);
    }
    if let Some(code) = cell::replica_from_env() {
        std::process::exit(code);
    }
    if let Err(error) = real::choose() {
        eprintln!("{error}");
        std::process::exit(2);
    }
    logs();
    let mut catalog = Vec::new();
    catalog.extend(r1::catalog());
    catalog.extend(density::catalog());
    catalog.extend(givesback::catalog());
    catalog.extend(isolation::catalog());
    catalog.extend(r2::catalog());
    catalog.extend(kills::catalog());
    catalog.extend(public::catalog());
    catalog.extend(sdksuite::catalog());
    catalog.extend(facade::catalog());
    catalog.extend(rest::catalog());
    catalog.extend(cli::catalog());
    runner::main(catalog)
}
