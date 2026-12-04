//! The run's parts that every host has: the command line's outcome and the reading of a task's
//! state.

use crate::cli::{self, Args};

/// What the command line asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    Run(Args),
    /// Print the usage line and end with status 2.
    Usage,
}

/// Reads the command line.
pub fn plan(args: &[std::ffi::OsString]) -> Plan {
    match cli::parse(args) {
        Ok(a) => Plan::Run(a),
        Err(cli::Refused) => Plan::Usage,
    }
}

/// Whether a task's `stat` text says it sleeps: the state after the last `)` is `S` or `I`.
pub fn asleep(stat: &[u8]) -> bool {
    let Some(close) = stat.iter().rposition(|&b| b == b')') else {
        return false;
    };
    let state = stat[close + 1..].iter().find(|b| !b.is_ascii_whitespace());
    matches!(state, Some(b'S' | b'I'))
}

#[cfg(test)]
#[path = "run.test.rs"]
mod tests;
