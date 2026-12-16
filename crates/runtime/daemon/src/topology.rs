//! What the network topology tells the network plane of a slot: once a slot generation is bound
//! to a sandbox's run, the hub's namespace identity, the slot's TAP (named for its stock or for
//! the create that built it), the generation's listeners and the guest's gateway, so each
//! `Admit` of the sandbox carries them ([`NetPlane::set_slot`]).
//!
//! The hub is `/run/netns/arhub-<tag>`; a host where it does not exist (no native networking,
//! or a host that is not Linux) states no slot, and the plane's `Admit` names no hub.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_identity::{NodeId, SandboxId};
use agentrun_net::{HostNames, IfName, LISTENER_V4, LISTENER_V6, SlotGeneration};
use agentrun_node::subsystems::{NetPlane, SlotFacts};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_config::{GuestProfile, NodeConfiguration};

/// Where named network namespaces are bound.
pub const NETNS_DIR: &str = "/run/netns";

/// The guest link's gateway: the second usable address of the link's subnet (the guest holds
/// the first).
pub fn gateway_of(cidr: &str) -> Option<IpAddr> {
    let (address, _) = cidr.split_once('/')?;
    Some(match address.parse::<IpAddr>().ok()? {
        IpAddr::V4(v4) => IpAddr::V4(Ipv4Addr::from(u32::from(v4).checked_add(2)?)),
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(u128::from(v6).checked_add(2)?)),
    })
}

/// The identity of the namespace bound at `path`: its device and inode.
pub fn namespace_identity(path: &Path) -> Option<wire::NamespaceIdentity> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    Some(wire::NamespaceIdentity {
        device: meta.dev(),
        inode: meta.ino(),
    })
}

/// The topology's view of the node's slots, which tells the network plane each bound slot.
pub struct SlotTopology {
    names: HostNames,
    hub_path: PathBuf,
    gateway: IpAddr,
    families: (bool, bool),
    net: Arc<NetPlane>,
}

impl std::fmt::Debug for SlotTopology {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlotTopology")
            .field("hub", &self.hub_path)
            .field("gateway", &self.gateway)
            .field("families", &self.families)
            .finish_non_exhaustive()
    }
}

impl SlotTopology {
    /// The topology of node `node` as `configuration` shapes its guest link, telling `net`.
    pub fn new(configuration: &NodeConfiguration, node: NodeId, net: Arc<NetPlane>) -> Self {
        let native = &configuration.network.native;
        let families = match native.guest_profile {
            GuestProfile::DualStack => (true, true),
            GuestProfile::Ipv4Only => (true, false),
            GuestProfile::Ipv6Only => (false, true),
        };
        let gateway = if families.0 {
            gateway_of(&native.guest_ipv4_cidr)
        } else {
            gateway_of(&native.guest_ipv6_cidr)
        }
        .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
        let names = HostNames::new(node);
        let hub_path = Path::new(NETNS_DIR).join(names.hub());
        SlotTopology {
            names,
            hub_path,
            gateway,
            families,
            net,
        }
    }

    /// The same topology with its hub bound at `path` (a test's).
    pub fn with_hub_path(mut self, path: PathBuf) -> Self {
        self.hub_path = path;
        self
    }

    /// The guest's gateway: where it reaches the node's servers.
    pub fn gateway(&self) -> IpAddr {
        self.gateway
    }

    /// The hub's path.
    pub fn hub_path(&self) -> &Path {
        &self.hub_path
    }

    /// The node's host-wide names.
    pub fn names(&self) -> &HostNames {
        &self.names
    }

    /// The facts of the slot generation `slot` of the TAP `tap`; none where the hub does not
    /// exist.
    pub fn facts(&self, tap: &IfName, slot: &SlotGeneration) -> Option<SlotFacts> {
        let jail = namespace_identity(&self.hub_path)?;
        let port = u32::from(slot.listener_port());
        let mut listeners = Vec::with_capacity(2);
        if self.families.0 {
            listeners.push(wire::Listener {
                address: LISTENER_V4.to_vec(),
                port,
            });
        }
        if self.families.1 {
            listeners.push(wire::Listener {
                address: LISTENER_V6.to_vec(),
                port,
            });
        }
        Some(SlotFacts {
            jail,
            interface: tap.as_str().to_owned(),
            listeners,
            gateway: self.gateway,
        })
    }

    /// Slot generation `slot` of the TAP `tap` now serves `sandbox`'s run: the network plane is
    /// told its facts, and the sandbox's admissions are sent again with them. Answers whether
    /// the slot was stated.
    pub fn slot_bound(&self, sandbox: SandboxId, tap: &IfName, slot: &SlotGeneration) -> bool {
        match self.facts(tap, slot) {
            Some(facts) => {
                self.net.set_slot(sandbox, facts);
                true
            }
            None => false,
        }
    }

    /// Whether the net plane holds the facts of the slot of `sandbox`: a slot the takeover and
    /// recovery know, against one they must find again.
    pub fn slot_known(&self, sandbox: &SandboxId) -> bool {
        self.net.slot_known(sandbox)
    }
}

#[cfg(test)]
#[path = "topology.test.rs"]
mod tests;
