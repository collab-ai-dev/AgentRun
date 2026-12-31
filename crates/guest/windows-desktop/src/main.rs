//! `agentrun-desktop-windows`: one desktop request on standard input, one descriptor on standard
//! output; exit status 0 with an answer, 1 for any refusal.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_windows_desktop::helper::{REQUEST_DEADLINE, run};
use agentrun_windows_desktop::native_system;
use agentrun_windows_desktop::store::{DESKTOP_FOLDER, RecordStore};

fn main() -> ExitCode {
    let store = RecordStore::new(DESKTOP_FOLDER);
    let system = native_system();
    let mut stdout = std::io::stdout().lock();
    let (exit, error) = run(
        std::io::stdin(),
        &mut stdout,
        &store,
        &system,
        REQUEST_DEADLINE,
    );
    if let Some(error) = error {
        eprintln!("agentrun-desktop-windows: {}", error.message());
    }
    ExitCode::from(u8::try_from(exit.code()).unwrap_or(1))
}
