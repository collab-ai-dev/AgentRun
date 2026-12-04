//! The node control tokens: each node's own, by node ID. A condemnation's delivery and its
//! release present the token of the node they reach and no other's; a node the collector holds
//! no token for is not called, and so never answers a condemnation.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use agentrun_identity::NodeId;

use crate::error::{CollectorError, InvalidConfigSnafu};

/// The shortest token, in bytes.
pub const TOKEN_MIN_BYTES: usize = 16;
/// The longest token, in bytes.
pub const TOKEN_MAX_BYTES: usize = 4_096;

/// Each node's control token. Never printed.
#[derive(Clone, Default)]
pub struct NodeTokens {
    by_node: Arc<HashMap<String, Arc<str>>>,
}

impl std::fmt::Debug for NodeTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never a token.
        f.debug_struct("NodeTokens")
            .field("nodes", &self.by_node.len())
            .finish_non_exhaustive()
    }
}

impl NodeTokens {
    /// The tokens of `text`: `node_id=token` entries separated by whitespace. One secret is one
    /// identity, so a node named twice or a token two nodes hold refuses the text whole; so do
    /// a node ID that does not parse, a token that is not 16 to 4096 bytes of visible ASCII, and
    /// a text with no entry. A refusal never quotes a token.
    pub fn parse(text: &str) -> Result<Self, CollectorError> {
        let mut by_node: HashMap<String, Arc<str>> = HashMap::new();
        let mut held: HashSet<&str> = HashSet::new();
        for (i, entry) in text.split_ascii_whitespace().enumerate() {
            let Some((node, token)) = entry.split_once('=') else {
                return refuse(format!(
                    "node control token entry {} is not node_id=token",
                    i + 1
                ));
            };
            let node = match NodeId::parse(node) {
                Ok(node) => node,
                Err(error) => {
                    return refuse(format!("node control token entry {}: {error}", i + 1));
                }
            };
            if !(TOKEN_MIN_BYTES..=TOKEN_MAX_BYTES).contains(&token.len())
                || !token.bytes().all(|b| b.is_ascii_graphic())
            {
                return refuse(format!(
                    "node {node}'s control token is not {TOKEN_MIN_BYTES} to {TOKEN_MAX_BYTES} bytes of visible ASCII"
                ));
            }
            if !held.insert(token) {
                return refuse(format!(
                    "node {node}'s control token is another node's: one secret is one identity"
                ));
            }
            if by_node.insert(node.to_string(), Arc::from(token)).is_some() {
                return refuse(format!("node {node} has two control tokens"));
            }
        }
        if by_node.is_empty() {
            return refuse("no node control token is given".to_owned());
        }
        Ok(NodeTokens {
            by_node: Arc::new(by_node),
        })
    }

    /// The token of `node_id`, when the collector holds one.
    pub fn of(&self, node_id: &str) -> Option<Arc<str>> {
        self.by_node.get(node_id).cloned()
    }

    /// Whether some node's token is `token`.
    pub fn holds(&self, token: &str) -> bool {
        self.by_node.values().any(|held| **held == *token)
    }

    /// How many nodes have a token.
    pub fn len(&self) -> usize {
        self.by_node.len()
    }

    /// Whether no node has a token.
    pub fn is_empty(&self) -> bool {
        self.by_node.is_empty()
    }
}

fn refuse(reason: String) -> Result<NodeTokens, CollectorError> {
    InvalidConfigSnafu { reason }.fail()
}

#[cfg(test)]
#[path = "keyring.test.rs"]
mod tests;
