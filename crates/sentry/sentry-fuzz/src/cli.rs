//! The command line: `agentrun-sentry-fuzz [--seconds N] [--seed N] [--hold-seconds N]`, each
//! value an unsigned 64-bit decimal.

use std::ffi::OsString;

/// The seed of a run that names none.
pub const DEFAULT_SEED: u64 = 0x9e37_79b9_7f4a_7c15;
/// The length of a run that names none.
pub const DEFAULT_SECONDS: u64 = 60;
/// The usage line, printed for any word the parser does not take.
pub const USAGE: &str = "usage: agentrun-sentry-fuzz [--seconds N] [--seed N] [--hold-seconds N]";
/// The status of a command line the parser refused.
pub const USAGE_STATUS: i32 = 2;

/// The parsed command line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Args {
    pub seconds: u64,
    pub seed: u64,
    /// How long a child that outlived its kill stays in place before the fuzzer ends.
    pub hold_seconds: u64,
}

impl Default for Args {
    fn default() -> Args {
        Args {
            seconds: DEFAULT_SECONDS,
            seed: DEFAULT_SEED,
            hold_seconds: 0,
        }
    }
}

/// A command line the fuzzer does not take: it prints [`USAGE`] and ends with [`USAGE_STATUS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused;

/// Parses the arguments after the program's name.
pub fn parse(args: &[OsString]) -> Result<Args, Refused> {
    let mut out = Args::default();
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let slot = match word.to_str() {
            Some("--seconds") => &mut out.seconds,
            Some("--seed") => &mut out.seed,
            Some("--hold-seconds") => &mut out.hold_seconds,
            _ => return Err(Refused),
        };
        *slot = words.next().and_then(number).ok_or(Refused)?;
    }
    Ok(out)
}

/// An unsigned 64-bit decimal: digits only.
fn number(word: &OsString) -> Option<u64> {
    let text = word.to_str()?;
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[cfg(test)]
#[path = "cli.test.rs"]
mod tests;
