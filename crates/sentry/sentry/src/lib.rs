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
pub mod spawn;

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
        Ok(cli::Command::Dump(d)) => dump(&d),
        Ok(command) => run(command),
    }
}

/// Runs the dump tool on the sentry `d.pid` names; a dump that fails prints one line and ends
/// with status 1.
fn dump(d: &cli::DumpArgs) -> i32 {
    use std::os::unix::ffi::OsStrExt;
    let path = |b: &Vec<u8>| std::path::PathBuf::from(std::ffi::OsStr::from_bytes(b));
    let options = agentrun_sentry_control::dump::DumpOptions {
        pid: d.pid,
        control: d.control.as_ref().map(path),
        symbols: d.symbols.as_ref().map(path),
    };
    let result = agentrun_sentry_control::dump::run(
        &options,
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
    );
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("agentrun-sentry: {e}");
            1
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn run(command: cli::Command) -> i32 {
    match command {
        cli::Command::Broker {
            channel,
            userns,
            network_namespaces,
        } => linux::broker::run(channel, userns, network_namespaces as usize),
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
