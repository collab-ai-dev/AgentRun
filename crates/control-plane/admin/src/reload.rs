//! New secrets, taken while the worker runs: at `SIGHUP`, and where a look at the files shows that
//! one changed. A token that a peer accepts no longer is so replaced before a lease passes, in
//! whatever order an operator changes the two sides.

use std::time::Duration;

use agentrun_secret_file::FileMarks;

use crate::config::{Flags, Tokens};
use crate::metrics::{AdminMetrics, Reload};

/// Between two looks at the files.
pub const LOOK_EVERY: Duration = Duration::from_secs(5);

/// The worker's secrets and the files they come from.
#[derive(Debug)]
pub struct Reloader {
    flags: Flags,
    tokens: Tokens,
    marks: FileMarks,
}

impl Reloader {
    /// Reads the files that `flags` name.
    pub fn read(flags: Flags) -> crate::Result<Self> {
        // Before the files are read: what changes meanwhile shows at the first look.
        let marks = Tokens::marks(&flags);
        let tokens = Tokens::read(&flags)?;
        Ok(Reloader {
            flags,
            tokens,
            marks,
        })
    }

    /// The secrets, which a reload replaces in every clone.
    pub fn tokens(&self) -> Tokens {
        self.tokens.clone()
    }

    /// Reads the files again where one changed, or where the worker is told to. Files that are
    /// refused change nothing, and are looked at again once they change.
    pub fn look(&mut self, is_told: bool, metrics: &AdminMetrics) {
        let marks = self.marks.again();
        if marks == self.marks && !is_told {
            return;
        }
        self.marks = marks;
        let how = match self.tokens.reload(&self.flags) {
            Ok(()) => {
                tracing::info!("the secret files were read again");
                Reload::Taken
            }
            Err(error) => {
                tracing::error!(%error, "the secret files are refused, and the secrets in use stay");
                Reload::Refused
            }
        };
        metrics.secret_reloads_total.with(how).inc();
    }
}

#[cfg(test)]
#[path = "reload.test.rs"]
mod tests;
