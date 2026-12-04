//! `agentrun-agent-windows`: the agent service of a Windows guest.
//!
//! | Mode | What it does |
//! |---|---|
//! | `--service` (or none) | Runs under the service control manager |
//! | `--foreground` | Runs in the console, as the native agent tests do |
//! | `--install-service` | Installs the service, or updates a stopped one; refuses a running one |
//! | `--wire-version` | Prints the wire version line the binary carries |
//! | `--agent-disk <out> <agent> <helper>` | Writes the agent disk and its attestation |

#![forbid(unsafe_code)]

use std::path::Path;
use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_windows_agent::{
    WIRE_VERSION_LINE, install_service, run_foreground, run_service, write_agent_disk,
};

fn report(result: Result<(), agentrun_windows_agent::Error>, what: &str) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("agentrun-agent-windows: {what}: {error}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["--wire-version"] => {
            println!("{WIRE_VERSION_LINE}");
            ExitCode::SUCCESS
        }
        [] | ["--service"] => report(run_service(), "the service failed"),
        ["--foreground"] => report(run_foreground(), "the agent failed"),
        ["--install-service"] => report(install_service(), "the installation failed"),
        ["--agent-disk", out, agent, helper] => report(
            write_agent_disk(Path::new(out), Path::new(agent), Path::new(helper)),
            "cannot write the agent disk",
        ),
        _ => {
            eprintln!("agentrun-agent-windows: no mode `{}`", args.join(" "));
            ExitCode::from(2)
        }
    }
}
