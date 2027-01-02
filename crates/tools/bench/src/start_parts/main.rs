//! `agentrun-bench-start-parts`: what the parts of a guest's start cost by themselves, without a
//! guest.
//!
//! - `slots`: the network's slots, in a network namespace of the bench's own.
//! - `processes`: the VMM processes of the stock and those spawned for a start, with no VM in them.
//! - `reads`: the read engine over an origin that answers after a set delay.
//! - `memory`: threads that read a memory chain through the pager.
//! - `disks`: a VM's writable disk laid out and opened, a sealed delta encoded, an image decoded.
//! - `devices`: block devices that a process serves, started, read and stopped.
//!
//! Each prints one JSON report, whose figures `scripts/bench-compare.py` compares. What a part
//! reads is checked against what was written. With its defaults a part runs for some seconds.
//!
//! Exit codes: 0 the run ended; 2 the flags were refused; 3 the run failed.

#![deny(unsafe_code)]

mod cell;
mod devices;
mod disks;
#[cfg(target_os = "linux")]
mod mapping;
mod memory;
mod processes;
mod reads;
mod slots;
mod stopping;

use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_bench::head::Head;
use agentrun_bench::levels::error::{EXIT_FAILED, Result};
use clap::{Parser, Subcommand};

/// What the parts of a guest's start cost by themselves.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-start-parts", version)]
struct Flags {
    /// Nothing else runs on this host.
    #[arg(long, global = true)]
    exclusive_host: bool,
    #[command(subcommand)]
    part: Part,
}

#[derive(Debug, Subcommand)]
enum Part {
    /// Builds, takes, recycles and sweeps network slots.
    Slots(slots::Args),
    /// Spawns, takes and ends VMM processes.
    Processes(processes::Args),
    /// Reads objects of a slow origin through the read engine.
    Reads(reads::Args),
    /// Reads a memory chain through the pager.
    Memory(memory::Args),
    /// Lays out, opens, encodes and decodes disks.
    Disks(disks::Args),
    /// Starts, reads and stops block devices that this process serves.
    Devices(devices::Args),
}

impl Part {
    fn name(&self) -> &'static str {
        match self {
            Part::Slots(_) => "slots",
            Part::Processes(_) => "processes",
            Part::Reads(_) => "reads",
            Part::Memory(_) => "memory",
            Part::Disks(_) => "disks",
            Part::Devices(_) => "devices",
        }
    }

    fn run(&self) -> Result<Vec<cell::Cell>> {
        match self {
            Part::Slots(args) => slots::run(args),
            Part::Processes(args) => processes::run(args),
            Part::Reads(args) => reads::run(args),
            Part::Memory(args) => memory::run(args),
            Part::Disks(args) => disks::run(args),
            Part::Devices(args) => devices::run(args),
        }
    }
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    let head = Head::open(
        format!("start-parts-{}", flags.part.name()),
        flags.exclusive_host,
    );
    match flags.part.run() {
        Ok(cells) => match head.print(&cells) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("agentrun-bench-start-parts: the report: {error}");
                ExitCode::from(EXIT_FAILED)
            }
        },
        Err(error) => {
            eprintln!("agentrun-bench-start-parts: {error}");
            ExitCode::from(error.exit_code())
        }
    }
}
