//! Admissions: one lifetime of one run's permission to use the network, named by a mark, and
//! what the network channel carries of one.

use std::fmt;
use std::net::IpAddr;

use agentrun_identity::SandboxId;
use agentrun_network_policy::PolicyDigest;
use agentrun_node_channel::net::v1 as wire;
use snafu::ensure;

use crate::error::{ChannelSnafu, PhaseSnafu, Result};
use crate::marks::{AdmissionMark, MarkRange, NetworkEpoch, Zone};

/// An admission's phase: `preparing` → `open` → `closing` → `retired`, never back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AdmissionPhase {
    /// Recorded before any gate opens.
    Preparing,
    /// The gates may be open.
    Open,
    /// A close began: the gates are closing or closed.
    Closing,
    /// Both gates are closed and a `Retire` is queued.
    Retired,
}

impl AdmissionPhase {
    /// The phase's text in a record.
    pub const fn as_str(self) -> &'static str {
        match self {
            AdmissionPhase::Preparing => "preparing",
            AdmissionPhase::Open => "open",
            AdmissionPhase::Closing => "closing",
            AdmissionPhase::Retired => "retired",
        }
    }

    /// The phase a record's text names; an unknown phase reads as `closing`, so recovery
    /// finishes its cut.
    pub fn read(text: &str) -> AdmissionPhase {
        match text {
            "preparing" => AdmissionPhase::Preparing,
            "open" => AdmissionPhase::Open,
            "retired" => AdmissionPhase::Retired,
            _ => AdmissionPhase::Closing,
        }
    }

    /// Moves to `next`: forward only. A phase moved to itself stays.
    pub fn advance(self, next: AdmissionPhase) -> Result<AdmissionPhase> {
        ensure!(
            next >= self,
            PhaseSnafu {
                from: self.as_str(),
                to: next.as_str(),
            }
        );
        Ok(next)
    }

    /// Whether the gates may be open in this phase, so a recovery or a close must cut them.
    pub const fn may_be_open(self) -> bool {
        matches!(self, AdmissionPhase::Open | AdmissionPhase::Closing)
    }
}

impl fmt::Display for AdmissionPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which admission: the epoch its mark was handed out in, and the mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdmissionKey {
    /// The epoch.
    pub epoch: NetworkEpoch,
    /// The mark.
    pub mark: AdmissionMark,
}

impl AdmissionKey {
    /// The key on the network channel.
    pub fn to_wire(self) -> wire::AdmissionKey {
        wire::AdmissionKey {
            network_epoch: self.epoch.to_string(),
            mark: self.mark.get(),
        }
    }

    /// A key the network channel carries, checked against the node's range.
    pub fn from_wire(key: &wire::AdmissionKey, range: MarkRange) -> Result<Self> {
        Ok(AdmissionKey {
            epoch: key.network_epoch.parse()?,
            mark: AdmissionMark::new(range, key.mark)?,
        })
    }
}

/// An admission: its key, the sandbox and run it belongs to, its count within that run, and the
/// effective digest fixed for its life.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Admission {
    /// The epoch and mark.
    pub key: AdmissionKey,
    /// The sandbox.
    pub sandbox: SandboxId,
    /// The run of the sandbox's network record.
    pub generation: u64,
    /// The count of admissions within that generation, from 1.
    pub admission: u64,
    /// The effective digest.
    pub policy_digest: PolicyDigest,
}

impl Admission {
    /// The admission's identity on the network channel.
    pub fn identity(&self) -> wire::AdmissionIdentity {
        wire::AdmissionIdentity {
            network_epoch: self.key.epoch.to_string(),
            sandbox_id: self.sandbox.to_string(),
            generation: self.generation,
            admission: self.admission,
            mark: self.key.mark.get(),
            policy_digest: self.policy_digest.to_string(),
        }
    }

    /// An identity the network channel carries, checked.
    pub fn from_identity(identity: &wire::AdmissionIdentity, range: MarkRange) -> Result<Self> {
        let refuse = |reason: &str| ChannelSnafu {
            reason: format!("an admission identity: {reason}"),
        };
        let sandbox = SandboxId::parse(&identity.sandbox_id)
            .ok()
            .ok_or_else(|| refuse("its sandbox does not parse").build())?;
        let policy_digest = PolicyDigest::parse(&identity.policy_digest)
            .ok()
            .ok_or_else(|| refuse("its policy digest does not parse").build())?;
        ensure!(identity.admission >= 1, refuse("admissions count from 1"));
        Ok(Admission {
            key: AdmissionKey {
                epoch: identity.network_epoch.parse()?,
                mark: AdmissionMark::new(range, identity.mark)?,
            },
            sandbox,
            generation: identity.generation,
            admission: identity.admission,
            policy_digest,
        })
    }
}

/// The hub's listener addresses: every generation's listeners are on them, on its zone's port.
pub const LISTENER_V4: [u8; 4] = [192, 0, 0, 8];

/// The hub's IPv6 listener address, `100::1` (a discard-only prefix).
pub const LISTENER_V6: [u8; 16] = [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];

/// A kernel namespace as the kernel names it: by its device and inode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NamespaceIdentity {
    /// The device.
    pub device: u64,
    /// The inode.
    pub inode: u64,
}

/// A TAP's counters as the kernel keeps them, from the host's side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkCounters {
    /// Bytes received: what the guest sent.
    pub rx_bytes: u64,
    /// Packets received.
    pub rx_packets: u64,
    /// Bytes sent: what the guest received.
    pub tx_bytes: u64,
    /// Packets sent.
    pub tx_packets: u64,
}

impl From<LinkCounters> for wire::LinkCounters {
    fn from(counters: LinkCounters) -> Self {
        wire::LinkCounters {
            rx_bytes: counters.rx_bytes,
            rx_packets: counters.rx_packets,
            tx_bytes: counters.tx_bytes,
            tx_packets: counters.tx_packets,
        }
    }
}

/// A live mount's forward: a connection the guest opens to `guest` goes to `host`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Forward {
    /// The gateway address and port the guest dials.
    pub guest: (IpAddr, u16),
    /// The mount server on the node's loopback.
    pub host: (IpAddr, u16),
}

/// Everything an `Admit` carries but the hub's descriptor, which travels beside it.
#[derive(Clone, Debug, PartialEq)]
pub struct AdmitPlan {
    /// The admission.
    pub admission: Admission,
    /// The hub's identity, which the descriptor must match.
    pub hub: NamespaceIdentity,
    /// The slot's TAP.
    pub interface: String,
    /// The slot generation's zone, whose port the listeners take.
    pub zone: Zone,
    /// Whether the slot carries IPv4 and IPv6.
    pub families: (bool, bool),
    /// The run's live mounts.
    pub forwards: Vec<Forward>,
    /// The run's export table, where it serves toolkits or exports.
    pub exports: Option<wire::Exports>,
    /// The TAP's counters as just read; `None` where they could not be read.
    pub counters: Option<LinkCounters>,
}

impl AdmitPlan {
    /// The listeners of the generation: one of each family the slot has.
    pub fn listeners(&self) -> Vec<wire::Listener> {
        let port = u32::from(self.zone.listener_port());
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
        listeners
    }

    /// The `Admit` message.
    pub fn message(&self) -> wire::Admit {
        let listener = |(address, port): (IpAddr, u16)| wire::Listener {
            address: match address {
                IpAddr::V4(v4) => v4.octets().to_vec(),
                IpAddr::V6(v6) => v6.octets().to_vec(),
            },
            port: u32::from(port),
        };
        wire::Admit {
            identity: Some(self.admission.identity()),
            jail: Some(wire::NamespaceIdentity {
                device: self.hub.device,
                inode: self.hub.inode,
            }),
            interface: self.interface.clone(),
            listeners: self.listeners(),
            forwards: self
                .forwards
                .iter()
                .map(|forward| wire::Forward {
                    guest: Some(listener(forward.guest)),
                    host: Some(listener(forward.host)),
                })
                .collect(),
            exports: self.exports.clone(),
            counters: self.counters.map(Into::into),
            open_flows: None,
        }
    }
}

/// The address a channel's listener carries, checked: four or sixteen bytes.
pub fn listener_address(listener: &wire::Listener) -> Result<(IpAddr, u16)> {
    let address = match listener.address.len() {
        4 => {
            let mut octets = [0u8; 4];
            octets.copy_from_slice(&listener.address);
            IpAddr::from(octets)
        }
        16 => {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&listener.address);
            IpAddr::from(octets)
        }
        _ => {
            return ChannelSnafu {
                reason: "a listener's address is neither four nor sixteen bytes",
            }
            .fail();
        }
    };
    let port = u16::try_from(listener.port).ok().ok_or_else(|| {
        ChannelSnafu {
            reason: "a listener's port is out of range",
        }
        .build()
    })?;
    Ok((address, port))
}

/// Checks that a received identity names the admission a key does.
pub fn same_key(identity: &wire::AdmissionIdentity, key: &AdmissionKey) -> bool {
    identity.mark == key.mark.get() && identity.network_epoch == key.epoch.to_string()
}

#[cfg(test)]
#[path = "admission.test.rs"]
mod tests;
