//! `agentrun-desktop-macos`: one accessibility request on standard input, one answer on standard
//! output, and an exit status that says whether to retry (0 answered, 75 busy, 1 refused).

#![forbid(unsafe_code)]

use std::process::ExitCode;

use agentrun_allocator as _;

fn main() -> ExitCode {
    let exit = agentrun_macos_desktop::run();
    ExitCode::from(u8::try_from(exit.code()).unwrap_or(1))
}
