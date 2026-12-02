//! `agentrun-agent-macos`: the launchd daemon of a macOS guest, the agent core over the macOS
//! platform.
//!
//! | Mode | What it does |
//! |---|---|
//! | (none) | The agent: the wire on vsock port 1024, forwards on 1025, the service's binding on 1026 |
//! | `--wire-version` | Prints the wire version line the binary carries |
//! | `--launchd-plist` | Prints the launchd daemon's property list, which image preparation installs |
//! | `--agent-disk <out> <agent> <helper>` | Writes the agent disk and its attestation |

#![forbid(unsafe_code)]

use std::process::ExitCode;

use agentrun_allocator as _;
use std::path::Path;

use agentrun_macos_agent::{WIRE_VERSION_LINE, agent, launchd, log, write_agent_disk};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [mode, out, agent_path, helper] = args.as_slice()
        && mode == "--agent-disk"
    {
        return match write_agent_disk(Path::new(out), Path::new(agent_path), Path::new(helper)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                log::line(&format!("cannot write the agent disk: {error}"));
                ExitCode::FAILURE
            }
        };
    }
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
