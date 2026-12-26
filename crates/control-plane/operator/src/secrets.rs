//! The operator's token and the certificate authority it trusts, from the files its flags name.
//! They are read again when one changed, at `SIGHUP`, and when the API refuses the token.

use std::path::PathBuf;

use agentrun_secret_file::{FileMarks, Token};

use crate::connect::Dialer;
use crate::error::{ConfigSnafu, Result};
use crate::metrics::OperatorMetrics;

/// What the operator shows the API, and whom it trusts to be the API.
#[derive(Debug)]
pub struct Secrets {
    /// The tenant's bearer token.
    pub token: Token,
    /// The client that trusts the API's certificate authority.
    pub dialer: Dialer,
    token_file: PathBuf,
    ca_file: Option<PathBuf>,
    marks: FileMarks,
}

impl Secrets {
    /// Reads the files.
    pub fn read(token_file: PathBuf, ca_file: Option<PathBuf>) -> Result<Self> {
        // Before the files are read: what changes meanwhile shows at the first look.
        let marks = FileMarks::of(std::iter::once(&token_file).chain(&ca_file));
        let token = Token::read(&token_file).or_else(|error| {
            let reason = error.to_string();
            ConfigSnafu { reason }.fail()
        })?;
        let dialer = Dialer::new(ca_file.as_deref())?;
        Ok(Secrets {
            token,
            dialer,
            token_file,
            ca_file,
            marks,
        })
    }

    /// Reads the files again where one changed, or where the operator is told to. Files that are
    /// refused change nothing, and are looked at again once they change.
    pub fn look(&mut self, is_told: bool, metrics: &OperatorMetrics) {
        let marks = self.marks.again();
        if marks == self.marks && !is_told {
            return;
        }
        self.marks = marks;
        match Self::read(self.token_file.clone(), self.ca_file.clone()) {
            Ok(next) => {
                self.token.replace(&next.token);
                self.dialer.replace(&next.dialer);
                metrics.secrets_current.set(1);
                tracing::info!("the token and the certificate authority were read again");
            }
            Err(error) => {
                metrics.secrets_current.set(0);
                tracing::error!(%error, "the token or the certificate authority is refused, and those in use stay");
            }
        }
    }
}

#[cfg(test)]
#[path = "secrets.test.rs"]
mod tests;
