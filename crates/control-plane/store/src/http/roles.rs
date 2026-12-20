//! Access roles: each caller presents a token of its own, and the store admits it to its role's
//! routes and to no other. No two roles share a token; `/healthz` needs none.

use std::fmt;

use crate::error::{ConfigSnafu, Result};

/// A caller's role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AccessRole {
    /// Tenants and policies, node registration and watch, operations, archives and handoffs,
    /// anchors, artifact reads, templates, network policies, the toolkit catalog, a toolkit's
    /// delete and push flag, tools release reads, the present copies a publishing node asks.
    ApiServer,
    /// Pending operations and leases, the node snapshot and node contact, the reap tenure, the
    /// tenant policy snapshot (quota reconciliation reads it), artifact staging and transitions,
    /// a published version's registration, toolkit settlement, the pushed toolkits, the toolkit
    /// allowlist, tools releases, archived counts and anchor states, evacuation progress, node
    /// notices, node retirement.
    AdminWorker,
    /// An origin's tenure, copies, condemnations, and the node snapshot (the admitted
    /// incarnations a condemnation is delivered to).
    Collector,
    /// The metrics route.
    Scraper,
}

/// The four roles' tokens.
#[derive(Clone)]
pub struct Tokens {
    api_server: String,
    admin_worker: String,
    collector: String,
    scraper: String,
}

impl fmt::Debug for Tokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Tokens(..)")
    }
}

/// Compares two byte strings in time that depends only on their lengths.
fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

impl Tokens {
    /// The roles' tokens; each must be at least 16 bytes and no two may be equal.
    pub fn new(
        api_server: String,
        admin_worker: String,
        collector: String,
        scraper: String,
    ) -> Result<Self> {
        let all = [&api_server, &admin_worker, &collector, &scraper];
        for (i, t) in all.iter().enumerate() {
            if t.len() < 16 {
                return ConfigSnafu {
                    reason: "a role's token is shorter than 16 bytes".to_owned(),
                }
                .fail();
            }
            if all[..i].iter().any(|o| o == t) {
                return ConfigSnafu {
                    reason: "two roles share a token".to_owned(),
                }
                .fail();
            }
        }
        Ok(Tokens {
            api_server,
            admin_worker,
            collector,
            scraper,
        })
    }

    /// The role a bearer token names, if any.
    pub fn role_of(&self, token: &str) -> Option<AccessRole> {
        let t = token.as_bytes();
        let mut found = None;
        for (role, expected) in [
            (AccessRole::ApiServer, &self.api_server),
            (AccessRole::AdminWorker, &self.admin_worker),
            (AccessRole::Collector, &self.collector),
            (AccessRole::Scraper, &self.scraper),
        ] {
            if same(t, expected.as_bytes()) {
                found = Some(role);
            }
        }
        found
    }
}

#[cfg(test)]
#[path = "roles.test.rs"]
mod tests;
