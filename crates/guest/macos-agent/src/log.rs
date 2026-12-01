//! The agent's log: one line each to standard error, which launchd writes to the daemon's log
//! file.

use std::io::Write;

/// Writes one line.
pub fn line(text: &str) {
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "agentrun-agent-macos: {text}");
}
