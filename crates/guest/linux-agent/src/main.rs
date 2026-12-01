//! `agentrun-agent`: PID 1 of every Linux guest, the agent core over the Linux platform.
//!
//! | Mode | What it does |
//! |---|---|
//! | (none) | The agent: its start, then the wire on vsock port 1024 and forwards on 1025 |
//! | `--wire-version` | Prints the wire version line the binary carries |
//! | `--net-init` | The network init the guest's init runs before the agent |
//!
//! The agent is exempt from the workspace's allocator rule: it links the system allocator.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use agentrun_linux_agent::{WIRE_VERSION_LINE, agent, log, net_init};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--wire-version") => {
            println!("{WIRE_VERSION_LINE}");
            ExitCode::SUCCESS
        }
        Some("--net-init") => match net_init() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                log::line(&format!("the network init failed: {error}"));
                ExitCode::FAILURE
            }
        },
        None => match agent() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                log::line(&format!("the agent cannot start: {error}"));
                ExitCode::FAILURE
            }
        },
        Some(_) => {
            log::line(&format!("no mode `{}`", args.join(" ")));
            ExitCode::from(2)
        }
    }
}
