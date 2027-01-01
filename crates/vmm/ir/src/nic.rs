//! The link a guest configures its NIC with, and whether a node gives the same one.
//!
//! A guest takes its addresses, its MTU and its gateway, as a permanent neighbour, at its boot, and
//! they stay in its memory. Restored on a node of another link it would run with no network, and
//! nothing would say why.

use std::net::IpAddr;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::spec::{MacAddress, Nic};

/// One family of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NicAddress {
    pub address: IpAddr,
    pub prefix: u8,
    pub gateway: IpAddr,
}

/// The link of a NIC, as the guest configured it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NicLink {
    pub mtu: u32,
    /// The gateway's, which the guest holds as a permanent neighbour.
    pub gateway_mac: MacAddress,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipv4: Option<NicAddress>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipv6: Option<NicAddress>,
}

impl Nic {
    /// The first part of this NIC, a saved guest's, that differs in `node`, the NIC a node gives
    /// its guests. Of a guest that keeps no link only the MAC is compared.
    pub fn first_difference(&self, node: &Nic) -> Option<&'static str> {
        if self.mac != node.mac {
            return Some("the guest's MAC address");
        }
        let (Some(kept), Some(given)) = (&self.link, &node.link) else {
            return None;
        };
        [
            ("the MTU", kept.mtu == given.mtu),
            (
                "the gateway's MAC address",
                kept.gateway_mac == given.gateway_mac,
            ),
            ("the IPv4 link", kept.ipv4 == given.ipv4),
            ("the IPv6 link", kept.ipv6 == given.ipv6),
        ]
        .into_iter()
        .find(|(_, same)| !same)
        .map(|(part, _)| part)
    }

    /// The name of the NIC's link: 16 hex digits, the same exactly where [`Nic::first_difference`]
    /// finds none. None for a guest that keeps no link.
    pub fn link_key(&self) -> Option<String> {
        let link = self.link.as_ref()?;
        let family = |family: &Option<NicAddress>| match family {
            Some(at) => format!("{}/{},{}", at.address, at.prefix, at.gateway),
            None => "-".to_owned(),
        };
        let text = format!(
            "agentrun-guest-link\n{}\n{}\n{}\n{}\n{}\n",
            self.mac,
            link.mtu,
            link.gateway_mac,
            family(&link.ipv4),
            family(&link.ipv6),
        );
        let digest = Sha256::digest(text.as_bytes());
        Some(hex::encode(digest.get(..8)?))
    }
}

#[cfg(test)]
#[path = "nic.test.rs"]
mod tests;
