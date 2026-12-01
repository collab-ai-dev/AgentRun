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

#[cfg(target_os = "linux")]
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

#[cfg(target_os = "linux")]
fn run(command: cli::Command) -> i32 {
    match command {
        cli::Command::Broker { channel, userns } => linux::broker::run(channel, userns),
        cli::Command::Run(o) => linux::start::run(&o),
        cli::Command::Help | cli::Command::Dump(_) => 1,
    }
}

/// The sentry runs on a Linux guest with the switcher only.
#[cfg(not(target_os = "linux"))]
fn run(_command: cli::Command) -> i32 {
    eprintln!("agentrun-sentry: unsupported: the sentry runs on Linux only");
    1
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
