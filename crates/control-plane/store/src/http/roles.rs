//! Access roles: each caller presents a token of its role, and the store admits it to its role's
//! routes and to no other. `/healthz` needs none.
//!
//! A role may have several tokens, so that one is changed without a gap: the store takes the new
//! one beside the old, the callers change, and the old one goes. No two roles share a token.

use std::fmt;
use std::sync::Arc;

use ahash::AHashMap;
use arc_swap::ArcSwap;
use sha2::{Digest, Sha256};

use crate::error::{ConfigSnafu, Result};
use crate::metrics::{RoleToken, TokenSlot};

/// The shortest token of a role.
pub const TOKEN_MIN_BYTES: usize = 16;

/// The longest token of a role.
pub const TOKEN_MAX_BYTES: usize = 4_096;

/// A caller's role. The route table says what each one reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, agentrun_metrics::LabelSet)]
#[label(name = "role")]
pub enum AccessRole {
    /// An API server.
    ApiServer,
    /// The admin worker, and the operator's tools.
    AdminWorker,
    /// The origin collector.
    Collector,
    /// Who reads the metrics.
    Scraper,
}

impl AccessRole {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            AccessRole::ApiServer => "API server",
            AccessRole::AdminWorker => "admin worker",
            AccessRole::Collector => "collector",
            AccessRole::Scraper => "scraper",
        }
    }
}

/// The tokens of each role, the oldest first. A role with none reaches nothing.
#[derive(Clone, Default)]
pub struct RoleTokens {
    pub api_server: Vec<String>,
    pub admin_worker: Vec<String>,
    pub collector: Vec<String>,
    pub scraper: Vec<String>,
}

impl fmt::Debug for RoleTokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RoleTokens(..)")
    }
}

/// The tokens a file holds: one to a line, blank lines aside.
pub fn tokens_of(text: &str) -> Vec<String> {
    let lines = text.lines().map(str::trim);
    lines.filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

/// Tokens by their digest: a lookup compares no secret, so its time tells nothing of one.
type Table = AHashMap<[u8; 32], RoleToken>;

fn digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

fn table_of(tokens: &RoleTokens) -> Result<Table> {
    let refuse = |reason: String| ConfigSnafu { reason }.fail();
    let mut table = Table::default();
    for (role, tokens) in [
        (AccessRole::ApiServer, &tokens.api_server),
        (AccessRole::AdminWorker, &tokens.admin_worker),
        (AccessRole::Collector, &tokens.collector),
        (AccessRole::Scraper, &tokens.scraper),
    ] {
        for (line, token) in tokens.iter().enumerate() {
            let visible = token.bytes().all(|b| b.is_ascii_graphic());
            if !visible || !(TOKEN_MIN_BYTES..=TOKEN_MAX_BYTES).contains(&token.len()) {
                return refuse(format!(
                    "token {} of the {} is not {TOKEN_MIN_BYTES} to {TOKEN_MAX_BYTES} visible \
                     ASCII bytes",
                    line + 1,
                    role.as_str()
                ));
            }
            let slot = match line {
                0 => TokenSlot::First,
                1 => TokenSlot::Second,
                _ => TokenSlot::Later,
            };
            if let Some(held) = table.insert(digest(token), RoleToken { role, token: slot }) {
                return refuse(if held.role == role {
                    format!("the {} has one token twice", role.as_str())
                } else {
                    "two roles share a token".to_owned()
                });
            }
        }
    }
    Ok(table)
}

/// The roles' tokens, replaced whole while the store runs.
pub struct Tokens {
    table: ArcSwap<Table>,
}

impl fmt::Debug for Tokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Tokens(..)")
    }
}

impl Tokens {
    /// One token for each role.
    pub fn new(
        api_server: String,
        admin_worker: String,
        collector: String,
        scraper: String,
    ) -> Result<Self> {
        Self::of(&RoleTokens {
            api_server: vec![api_server],
            admin_worker: vec![admin_worker],
            collector: vec![collector],
            scraper: vec![scraper],
        })
    }

    /// The tokens of `tokens`: each 16 to 4,096 visible ASCII bytes, and none twice.
    pub fn of(tokens: &RoleTokens) -> Result<Self> {
        Ok(Tokens {
            table: ArcSwap::from_pointee(table_of(tokens)?),
        })
    }

    /// Replaces every token. Tokens that do not check replace none.
    pub fn replace(&self, tokens: &RoleTokens) -> Result<()> {
        self.table.store(Arc::new(table_of(tokens)?));
        Ok(())
    }

    /// The role a bearer token names, if any, and which of the role's tokens it is.
    pub fn role_of(&self, token: &str) -> Option<RoleToken> {
        self.table.load().get(&digest(token)).copied()
    }
}

#[cfg(test)]
#[path = "roles.test.rs"]
mod tests;
