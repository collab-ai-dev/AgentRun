//! The sentry binary.

#![deny(unsafe_code)]

pub mod backend;
pub mod cli;
pub mod control;
pub mod endwait;
pub mod error;
pub mod filter;
pub mod log;
pub mod maker;
pub mod metrics;
pub mod plan;
pub mod watch;
pub mod watchdog;

// The sentry's Linux half is x86_64's: its own filter, the switcher and the signal frames it
// reads are that architecture's. Every other host builds the refusal below.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod linux;
pub mod pause;

/// Runs the sentry with its arguments; answers the process's exit status.
pub fn main_with(args: &[std::ffi::OsString]) -> i32 {
    match cli::parse(args) {
        Err(e) => {
            eprintln!("agentrun-sentry: {e}");
            1
        }
        Ok(cli::Command::Help) => {
            print!("{}", cli::USAGE);
            0
        }
        Ok(cli::Command::Dump(_)) => {
            // The dump tool (its `/proc` reader, unwinder and demangler) is not built.
            eprintln!("agentrun-sentry: unsupported: the dump tool is not built");
            1
        }
        Ok(command) => run(command),
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn run(command: cli::Command) -> i32 {
    match command {
        cli::Command::Broker { channel, userns } => linux::broker::run(channel, userns),
        cli::Command::Run(o) => linux::start::run(&o),
        cli::Command::Help | cli::Command::Dump(_) => 1,
    }
}

/// The sentry runs on an x86_64 Linux guest with the switcher only.
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn run(_command: cli::Command) -> i32 {
    eprintln!("agentrun-sentry: unsupported: the sentry runs on x86_64 Linux only");
    1
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
