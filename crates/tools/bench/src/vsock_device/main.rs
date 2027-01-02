//! `agentrun-bench-vsock-device`: the loads that guests put on a VMM's vsock device, against a VMM
//! started by hand. No node, no template and no agent: an initramfs of one program is the guest.
//!
//! The loads run one after the other on one guest: messages on one stream and on many, messages
//! that all reach the device at once, as many streams as the device takes, bytes each way, messages
//! beside streams that move bytes or whose guest does not read, and the ends of a stream in every
//! order. For each it tells the bytes, the time, the guest's interrupts and the VMM's descriptors.
//! After each, the guest has no stream left and the VMM no descriptor more than before.
//!
//! Run it for each VMM after a change of its vsock device or of the guest's kernel.
//!
//! Exit codes: 0 every load passed; 1 one did not, and the report says why; 2 the flags were
//! refused; 3 the run failed.

#![forbid(unsafe_code)]

mod guest;
mod initramfs;
mod loads;
mod vmm;

use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_bench::head::Head;
use agentrun_bench::levels::error::{EXIT_FAILED, Result, UsageSnafu};
use clap::Parser;
use snafu::ensure;

use crate::loads::{Plan, Player, Told};
use crate::vmm::Vmm;

/// The loads of guests on a VMM's vsock device.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-vsock-device", version)]
struct Cli {
    #[command(flatten)]
    vmm: vmm::Args,
    #[command(flatten)]
    plan: Plan,
    /// The operator attests that this host runs nothing else for the run.
    #[arg(long)]
    exclusive_host: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let head = Head::open("vsock-device", cli.exclusive_host);
    let told = match run(&cli) {
        Ok(told) => told,
        Err(error) => {
            eprintln!("agentrun-bench-vsock-device: {error}");
            return ExitCode::from(error.exit_code());
        }
    };
    if let Err(error) = head.print(&told) {
        eprintln!("agentrun-bench-vsock-device: the report: {error}");
        return ExitCode::from(EXIT_FAILED);
    }
    let passed = told.iter().all(|one| one.wrong.is_empty());
    ExitCode::from(u8::from(!passed))
}

fn run(cli: &Cli) -> Result<Vec<Told>> {
    ensure!(
        (1..1_000).contains(&cli.plan.streams) && cli.plan.rounds > 0,
        UsageSnafu {
            message: "--streams is from 1 to 999, and --rounds at least 1",
        }
    );
    room_for_descriptors();
    let mut vmm = Vmm::start(&cli.vmm)?;
    let mut player = Player::on(&mut vmm, &cli.plan)?;
    let mut told = Vec::new();
    for load in cli.plan.loads() {
        let one = player.play(load)?;
        eprintln!("{}", line(&one));
        told.push(one);
    }
    Ok(told)
}

/// A load in one line.
fn line(told: &Told) -> String {
    let each = told.micros.map_or_else(String::new, |of| {
        format!(", each p50 {:.0} us, most {:.0} us", of.p50, of.max)
    });
    let verdict = if told.wrong.is_empty() {
        "ok".to_owned()
    } else {
        format!("WRONG: {}", told.wrong.join("; "))
    };
    format!(
        "{:?}: {} streams, {} bytes, {:.1} ms{each}; interrupts {} and {}; descriptors {} to {}; \
         {verdict}",
        told.load,
        told.streams,
        told.bytes,
        told.millis,
        told.received_interrupts,
        told.sent_interrupts,
        told.descriptors_before,
        told.descriptors_most,
    )
}

/// Both ends of the most streams that a device takes need more descriptors than a shell's limit,
/// and the VMM inherits this process's.
#[cfg(target_os = "linux")]
fn room_for_descriptors() {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let limit = getrlimit(Resource::Nofile);
    let raised = Rlimit {
        current: limit.maximum,
        maximum: limit.maximum,
    };
    if let Err(error) = setrlimit(Resource::Nofile, raised) {
        eprintln!("agentrun-bench-vsock-device: the limit of descriptors stays: {error}");
    }
}

/// Only Linux has these VMMs.
#[cfg(not(target_os = "linux"))]
fn room_for_descriptors() {}
