//! The entry of `agentrun-sentry-fuzz`.

#![forbid(unsafe_code)]

use agentrun_allocator as _;

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    std::process::exit(agentrun_sentry_fuzz::main_with(&args));
}
