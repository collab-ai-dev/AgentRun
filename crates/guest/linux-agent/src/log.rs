//! The agent's log: one line each to standard error, which the init leaves on the console.

use std::io::Write;

/// Writes one line.
pub fn line(text: &str) {
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "agentrun-agent: {text}");
}
