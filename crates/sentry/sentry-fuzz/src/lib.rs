//! The sentry's dispatch fuzzer: a program that runs as a process inside the sentry, as root. It
//! forks one child at a time until its time runs out; each child makes seeded random system
//! calls from four threads. **The oracle is crash and hang only**: a sentry death fails the
//! run, and a child that outlives its kill by 20 s fails it.
//!
//! - [`rng`]: the xorshift64 generator every draw comes from;
//! - [`mix`]: the draws, exactly ([`CallMix`], [`ChildRng`], [`ParentRng`]), so a seed means the
//!   same run on every host;
//! - [`tally`]: the counts every child adds to, and the run's lines;
//! - [`cli`]: the command line;
//! - Linux on x86_64 only: the child ([`FuzzChild`]), the parent, and the one module of unsafe
//!   code (`sys`). Elsewhere the program refuses to run.

#![deny(unsafe_code)]

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod child;
pub mod cli;
pub mod mix;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod parent;
pub mod rng;
pub mod run;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod sys;
pub mod tally;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub use child::FuzzChild;
pub use mix::{CallMix, ChildRng, Draw, ParentRng};
pub use rng::Rng;
pub use tally::Tally;

/// Runs the fuzzer with the arguments after its name; answers the process's exit status.
pub fn main_with(args: &[std::ffi::OsString]) -> i32 {
    match run::plan(args) {
        run::Plan::Usage => {
            println!("{}", cli::USAGE);
            cli::USAGE_STATUS
        }
        run::Plan::Run(a) => start(&a),
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn start(args: &cli::Args) -> i32 {
    parent::run(args)
}

/// The fuzzer runs only where the sentry does: Linux on x86_64.
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn start(_args: &cli::Args) -> i32 {
    eprintln!("agentrun-sentry-fuzz: unsupported: the fuzzer runs on Linux on x86_64 only");
    1
}
