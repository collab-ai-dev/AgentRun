//! The bearer tokens that a process presents to its peers, each read from a file. A reload
//! replaces one whole while calls use it: every clone of a [`Token`] or of a [`NodeTokens`] is the
//! same, and a call takes the value once.

use std::path::Path;
use std::sync::Arc;

use agentrun_identity::NodeId;
use ahash::{AHashMap, AHashSet};
use arc_swap::ArcSwap;

use crate::error::{Error, RefusedSnafu, TokenSnafu};
use crate::read::{read_secret_file, read_secret_list};

/// The shortest token, in bytes.
pub const TOKEN_MIN_BYTES: usize = 16;
/// The longest token, in bytes.
pub const TOKEN_MAX_BYTES: usize = 4_096;

fn is_token(text: &str) -> bool {
    (TOKEN_MIN_BYTES..=TOKEN_MAX_BYTES).contains(&text.len())
        && text.bytes().all(|b| b.is_ascii_graphic())
}

fn refuse<T>(reason: String) -> Result<T, Error> {
    TokenSnafu { reason }.fail()
}

/// The text of a file that holds tokens.
fn text(path: &Path, bytes: Vec<u8>) -> Result<String, Error> {
    String::from_utf8(bytes).or_else(|_| {
        RefusedSnafu {
            path,
            reason: "it is not text",
        }
        .fail()
    })
}

/// A token that the process presents under a role of its own. Never printed.
#[derive(Clone)]
pub struct Token {
    value: Arc<ArcSwap<Arc<str>>>,
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(..)")
    }
}

impl Token {
    /// The token `text` holds, the space around it aside. A refusal never quotes it.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let token = text.trim();
        if !is_token(token) {
            return refuse(format!(
                "a token is not {TOKEN_MIN_BYTES} to {TOKEN_MAX_BYTES} bytes of visible ASCII"
            ));
        }
        Ok(Token {
            value: Arc::new(ArcSwap::from_pointee(Arc::from(token))),
        })
    }

    /// Reads a secret file that holds one token.
    pub fn read(path: &Path) -> Result<Self, Error> {
        let token = Self::parse(&text(path, read_secret_file(path)?)?);
        token.or_else(|error| {
            RefusedSnafu {
                path,
                reason: error.to_string(),
            }
            .fail()
        })
    }

    /// The token as it is now.
    pub fn get(&self) -> Arc<str> {
        Arc::clone(&self.value.load())
    }

    /// Whether the token is `other`.
    pub fn is(&self, other: &str) -> bool {
        ***self.value.load() == *other
    }

    /// Takes the token of `next`, in every clone of this one.
    pub fn replace(&self, next: &Token) {
        self.value.store(Arc::new(next.get()));
    }
}

type ByNode = AHashMap<String, Arc<str>>;

/// Each node's control token: a call to a node presents the token of the node it reaches and no
/// other's, and a node that has none here is not called. Never printed.
#[derive(Clone, Default)]
pub struct NodeTokens {
    by_node: Arc<ArcSwap<ByNode>>,
}

impl std::fmt::Debug for NodeTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never a token.
        f.debug_struct("NodeTokens")
            .field("nodes", &self.len())
            .finish_non_exhaustive()
    }
}

impl NodeTokens {
    /// The tokens of `text`: `node_id=token` entries separated by whitespace. One secret is one
    /// identity, so a node named twice or a token two nodes hold refuses the text whole; so do
    /// a node ID that does not parse, a token that is not 16 to 4096 bytes of visible ASCII, and
    /// a text with no entry. A refusal never quotes a token.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let mut by_node = ByNode::new();
        let mut held: AHashSet<&str> = AHashSet::new();
        for (i, entry) in text.split_ascii_whitespace().enumerate() {
            let nth = i + 1;
            let Some((node, token)) = entry.split_once('=') else {
                return refuse(format!(
                    "node control token entry {nth} is not node_id=token"
                ));
            };
            let node = match NodeId::parse(node) {
                Ok(node) => node,
                Err(error) => return refuse(format!("node control token entry {nth}: {error}")),
            };
            if !is_token(token) {
                return refuse(format!(
                    "node {node}'s control token is not {TOKEN_MIN_BYTES} to {TOKEN_MAX_BYTES} \
                     bytes of visible ASCII"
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
            by_node: Arc::new(ArcSwap::from_pointee(by_node)),
        })
    }

    /// Reads the file that holds them, one entry a line.
    pub fn read(path: &Path) -> Result<Self, Error> {
        let tokens = Self::parse(&text(path, read_secret_list(path)?)?);
        tokens.or_else(|error| {
            RefusedSnafu {
                path,
                reason: error.to_string(),
            }
            .fail()
        })
    }

    /// The token of `node_id`, where the process holds one.
    pub fn of(&self, node_id: &str) -> Option<Arc<str>> {
        self.by_node.load().get(node_id).cloned()
    }

    /// Whether some node's token is `token`.
    pub fn holds(&self, token: &str) -> bool {
        self.by_node.load().values().any(|held| **held == *token)
    }

    /// How many nodes have a token.
    pub fn len(&self) -> usize {
        self.by_node.load().len()
    }

    /// Whether no node has a token.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Takes the tokens of `next`, in every clone of this table.
    pub fn replace(&self, next: &NodeTokens) {
        self.by_node.store(next.by_node.load_full());
    }
}

#[cfg(test)]
#[path = "tokens.test.rs"]
mod tests;
