//! The collector's secrets, from the files that its configuration names. They are read again when
//! one changed and at `SIGHUP`, all of them or none, while a round goes on.

use std::path::PathBuf;

use agentrun_secret_file::{FileMarks, NodeTokens, Token};

use crate::config::CollectorConfig;
use crate::error::{CollectorError, InvalidConfigSnafu};

/// The collector's tokens. Every clone of one is the same, and a look replaces it.
#[derive(Debug)]
pub struct Secrets {
    /// The token of the store's collector role.
    pub store: Token,
    /// Each node's control token.
    pub nodes: NodeTokens,
    store_file: PathBuf,
    nodes_file: PathBuf,
    marks: FileMarks,
}

impl Secrets {
    /// Reads the files that `config` names.
    pub fn read(config: &CollectorConfig) -> Result<Self, CollectorError> {
        Self::of(
            config.store_token_file.clone(),
            config.node_control_token_file.clone(),
        )
    }

    fn of(store_file: PathBuf, nodes_file: PathBuf) -> Result<Self, CollectorError> {
        let refused = |error: agentrun_secret_file::Error| {
            let reason = error.to_string();
            InvalidConfigSnafu { reason }.build()
        };
        // Before the files are read: what changes meanwhile shows at the next look.
        let marks = FileMarks::of([&store_file, &nodes_file]);
        let store = Token::read(&store_file).map_err(refused)?;
        let nodes = NodeTokens::read(&nodes_file).map_err(refused)?;
        // One secret is one identity: no node holds the token that the store knows.
        if nodes.holds(&store.get()) {
            let reason = "the store token is also a node's control token".to_owned();
            return InvalidConfigSnafu { reason }.fail();
        }
        Ok(Secrets {
            store,
            nodes,
            store_file,
            nodes_file,
            marks,
        })
    }

    /// Reads the files again where one changed, or where the collector is told to, and answers
    /// whether it did. Files that are refused change nothing, and are looked at again once they
    /// change.
    pub fn look(&mut self, is_told: bool) -> Result<bool, CollectorError> {
        let marks = self.marks.again();
        if marks == self.marks && !is_told {
            return Ok(false);
        }
        self.marks = marks;
        let next = Self::of(self.store_file.clone(), self.nodes_file.clone())?;
        self.store.replace(&next.store);
        self.nodes.replace(&next.nodes);
        Ok(true)
    }
}

#[cfg(test)]
#[path = "secrets.test.rs"]
mod tests;
