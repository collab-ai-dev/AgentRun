//! What a replica asks of the addresses that nodes state.
//!
//! A node says at its registration where it is, and the cell's credentials follow it there: its
//! control token, the environment of a create. So a registration is refused whose address no peer
//! of this cell has ([`NodeAddresses::check`]), and every dial asks again, of the address the name
//! resolved to and of the certificate shown ([`NodeGuard`]).

use std::sync::Arc;

use agentrun_error::PublicCode;
use agentrun_internal_api::models::NodeRegistrationRequest;
use agentrun_tls::{AddressRule, HopOrigin, NODE_NAME, PeerDemand, PeerGuard};
use http::Uri;

use crate::error::{ApiError, Result};
use crate::metrics::{REPLICA_METRICS, RegistrationLabel};
use crate::registry::NodeTable;

/// The origin of an address a node states: with its scheme, or `host:port` over TLS.
pub fn origin_of(address: &str) -> Result<HopOrigin, agentrun_tls::Error> {
    if address.contains("://") {
        HopOrigin::parse(address)
    } else {
        HopOrigin::parse(&format!("https://{address}"))
    }
}

/// Which addresses nodes may state, and whether their certificates must name them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NodeAddresses {
    /// Where a node may be.
    pub rule: Arc<AddressRule>,
    /// Whether the certificate a node shows must carry its ID.
    pub names: bool,
}

impl NodeAddresses {
    /// Refuses a registration that states an address which does not read or which no node of this
    /// cell has.
    pub fn check(&self, request: &NodeRegistrationRequest) -> Result<()> {
        let stated = [
            ("control_address", Some(&request.control_address)),
            // A node that serves its data plane on a socket of its host states none.
            (
                "data_plane_address",
                Some(&request.data_plane_address).filter(|address| !address.is_empty()),
            ),
            ("fact_address", request.fact_address.as_ref()),
        ];
        for (field, address) in stated {
            let Some(address) = address else { continue };
            let refuse = |code, label, error: agentrun_tls::Error| {
                REPLICA_METRICS
                    .node_registrations_refused_total
                    .with(label)
                    .inc();
                tracing::warn!(
                    node = %request.instance.node_id,
                    field,
                    reason = %error,
                    "a registration states an address this replica does not dial"
                );
                ApiError::refused(code, format!("{field}: {error}"))
            };
            let origin = origin_of(address).map_err(|error| {
                refuse(
                    PublicCode::InvalidRequest,
                    RegistrationLabel::Malformed,
                    error,
                )
            })?;
            self.rule.check(&origin).map_err(|error| {
                refuse(PublicCode::Forbidden, RegistrationLabel::Address, error)
            })?;
        }
        Ok(())
    }
}

/// What a dial asks of a node beside a certificate of the cell. The control store is not asked:
/// the operator's configuration names it.
#[derive(Debug)]
pub struct NodeGuard {
    addresses: NodeAddresses,
    store: Option<Uri>,
    nodes: Arc<NodeTable>,
}

impl NodeGuard {
    /// The guard of the nodes in `nodes`, for a replica whose control store is at `store`.
    pub fn new(addresses: NodeAddresses, store: &str, nodes: Arc<NodeTable>) -> Self {
        NodeGuard {
            addresses,
            store: store.parse().ok(),
            nodes,
        }
    }
}

impl PeerGuard for NodeGuard {
    fn demand(&self, origin: &Uri) -> Option<PeerDemand> {
        let authority = origin.authority()?;
        let store = self.store.as_ref().and_then(Uri::authority);
        if store == Some(authority) {
            return None;
        }
        let name = self.addresses.names.then(|| {
            let states = |address: &str| {
                origin_of(address).is_ok_and(|stated| {
                    let stated = stated.as_str().rsplit('/').next();
                    stated.is_some_and(|stated| authority.as_str().eq_ignore_ascii_case(stated))
                })
            };
            let view = self.nodes.view();
            let node = view.nodes().find(|node| {
                states(&node.control_origin) || node.fact_address.as_deref().is_some_and(states)
            });
            // A node that left while its call was made has no name, which no certificate carries.
            format!(
                "{NODE_NAME}{}",
                node.map(|node| node.node_id.as_str()).unwrap_or_default()
            )
        });
        Some(PeerDemand {
            addresses: Arc::clone(&self.addresses.rule),
            name,
        })
    }
}

#[cfg(test)]
#[path = "addresses.test.rs"]
mod tests;
