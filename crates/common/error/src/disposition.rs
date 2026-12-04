//! Side-effect dispositions: what every node operation and VMM driver call reports.

use std::fmt;
use std::str::FromStr;

use crate::public::UnknownCode;

/// Whether an operation's side effect happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Disposition {
    /// Nothing changed; the caller may retry by its cause.
    NotApplied,
    /// The effect happened.
    Applied,
    /// The VM survived a failed capture.
    StillRunning,
    /// The VM no longer exists.
    Gone,
    /// The effect may have happened: keep the resources, reconcile, never release on a guess.
    Indeterminate,
}

impl Disposition {
    /// The disposition's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Disposition::NotApplied => "not_applied",
            Disposition::Applied => "applied",
            Disposition::StillRunning => "still_running",
            Disposition::Gone => "gone",
            Disposition::Indeterminate => "indeterminate",
        }
    }

    /// Whether a caller may release the resources the operation held.
    pub const fn may_release(self) -> bool {
        matches!(self, Disposition::NotApplied | Disposition::Gone)
    }
}

impl FromStr for Disposition {
    type Err = UnknownCode;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "not_applied" => Ok(Disposition::NotApplied),
            "applied" => Ok(Disposition::Applied),
            "still_running" => Ok(Disposition::StillRunning),
            "gone" => Ok(Disposition::Gone),
            "indeterminate" => Ok(Disposition::Indeterminate),
            _ => Err(UnknownCode),
        }
    }
}

impl fmt::Display for Disposition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
