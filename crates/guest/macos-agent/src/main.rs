//! `agentrun-agent-macos`: the launchd daemon of a macOS guest, the agent core over the macOS
//! platform.
//!
//! | Mode | What it does |
//! |---|---|
//! | (none) | The agent: the wire on vsock port 1024, forwards on 1025, the service's binding on 1026 |
//! | `--wire-version` | Prints the wire version line the binary carries |
//! | `--launchd-plist` | Prints the launchd daemon's property list, which image preparation installs |

#![forbid(unsafe_code)]

use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_macos_agent::{WIRE_VERSION_LINE, agent, launchd, log};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--wire-version") => {
            println!("{WIRE_VERSION_LINE}");
            ExitCode::SUCCESS
        }
        Some("--launchd-plist") => {
            print!("{}", launchd::daemon_plist());
            ExitCode::SUCCESS
        }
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
