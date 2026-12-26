//! Where the nodes may be. A node states its addresses itself, and its control token follows them:
//! every dial of one asks here, whatever the store holds.

use std::sync::Arc;

use agentrun_tls::{AddressRule, StatedNodes};

use crate::config::Flags;
use crate::error::{ConfigSnafu, Result};

/// What a dial asks of a node's address, and of its certificate.
#[derive(Clone, Debug)]
pub struct NodeAddresses {
    rule: Arc<AddressRule>,
    names: bool,
}

impl NodeAddresses {
    /// What the flags say. Where they say nothing, it follows how this process reaches the store
    /// and the API servers.
    pub fn of(flags: &Flags) -> Result<Self> {
        let allowed = flags.node_allowed_cidr.iter().map(|text| {
            text.parse().map_err(|_| {
                let reason = format!("--node-allowed-cidr: {text:?} is not a CIDR");
                ConfigSnafu { reason }.build()
            })
        });
        let allowed = allowed.collect::<Result<_>>()?;
        let peers = std::iter::once(&flags.store_url).chain(&flags.api_server_url);
        let rule = AddressRule::beside(peers.map(String::as_str), flags.node_require_tls, allowed);
        Ok(NodeAddresses {
            rule: Arc::new(rule),
            names: flags.node_require_name,
        })
    }

    /// The guard of a client that dials one address of each node: its control address or that of
    /// its facts.
    pub fn guard(&self) -> Arc<StatedNodes> {
        Arc::new(StatedNodes::new(Arc::clone(&self.rule), self.names))
    }
}

#[cfg(test)]
#[path = "addresses.test.rs"]
mod tests;
