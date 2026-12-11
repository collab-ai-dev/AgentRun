//! The proof that nothing of a retiring mark epoch is left: the sockets whose mark lies in the
//! node's range, in the host namespace and in the hub. Its TCP connections are destroyed first
//! (a failed destroy is only counted), then every TCP and UDP socket of the range is listed
//! again: what is left refuses the proof. A UDP socket is never destroyed: its holder would send
//! again under its mark, so a socket left holding one keeps the epoch retiring.

use agentrun_network_policy::Family;

use crate::conntrack::{IPPROTO_TCP, IPPROTO_UDP, SockEntry};
use crate::error::Result;
use crate::exchange::NetlinkQuery;
use crate::marks::MarkRange;

const FAMILIES: [Family; 2] = [Family::V4, Family::V6];

/// The sockets of one namespace an epoch's proof lists and cuts.
pub trait EpochSockets {
    /// The `protocol` sockets of `family` the proof covers.
    fn list(&mut self, family: Family, protocol: u8) -> Result<Vec<SockEntry>>;
    /// Destroys one of them.
    fn destroy(&mut self, entry: &SockEntry) -> Result<()>;
}

/// The sockets of a sock_diag query: every one, or with `marks` `(value, mask)` those whose
/// mark matches.
#[derive(Debug)]
pub struct DiagSockets<'a> {
    /// The query of the namespace.
    pub query: &'a mut NetlinkQuery,
    /// The mark condition.
    pub marks: Option<(u32, u32)>,
}

impl EpochSockets for DiagSockets<'_> {
    fn list(&mut self, family: Family, protocol: u8) -> Result<Vec<SockEntry>> {
        self.query.sockets(family, protocol, self.marks)
    }

    fn destroy(&mut self, entry: &SockEntry) -> Result<()> {
        self.query.destroy_socket(entry)
    }
}

/// What a sweep of one namespace did and left.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leftover {
    /// The TCP connections destroyed.
    pub destroyed: usize,
    /// The sockets of the epoch still there.
    pub left: Vec<SockEntry>,
}

/// Destroys the TCP connections `sockets` lists, a failed destroy ignored, then lists every TCP
/// and UDP socket again.
pub fn sweep_epoch(sockets: &mut dyn EpochSockets) -> Result<Leftover> {
    let mut destroyed = 0;
    for family in FAMILIES {
        for entry in sockets.list(family, IPPROTO_TCP)? {
            if sockets.destroy(&entry).is_ok() {
                destroyed += 1;
            }
        }
    }
    let mut left = Vec::new();
    for family in FAMILIES {
        for protocol in [IPPROTO_TCP, IPPROTO_UDP] {
            left.extend(sockets.list(family, protocol)?);
        }
    }
    Ok(Leftover { destroyed, left })
}

/// The mark condition `(value, mask)` of every mark of `range`.
pub fn host_marks(range: MarkRange) -> (u32, u32) {
    (range.prefix(), range.mask())
}

/// What the sweeps of the host namespace and of the hub left of an epoch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EpochProof {
    /// The host namespace's.
    pub host: Leftover,
    /// The hub's.
    pub hub: Leftover,
}

impl EpochProof {
    /// Whether nothing of the epoch is left.
    pub fn holds(&self) -> bool {
        self.host.left.is_empty() && self.hub.left.is_empty()
    }

    /// Why the proof does not hold, naming up to four of the sockets left; none when it holds.
    pub fn refusal(&self) -> Option<String> {
        if self.holds() {
            return None;
        }
        let count = self.host.left.len() + self.hub.left.len();
        let named: Vec<String> = self
            .host
            .left
            .iter()
            .map(|entry| ("host", entry))
            .chain(self.hub.left.iter().map(|entry| ("hub", entry)))
            .take(4)
            .map(|(place, entry)| {
                let protocol = if entry.protocol == IPPROTO_UDP {
                    "udp"
                } else {
                    "tcp"
                };
                format!(
                    "{place} {protocol} {}:{} -> {}:{}",
                    entry.local, entry.local_port, entry.remote, entry.remote_port
                )
            })
            .collect();
        Some(format!(
            "{count} socket(s) of the retiring epoch are left: {}",
            named.join(", ")
        ))
    }
}

#[cfg(test)]
#[path = "epoch.test.rs"]
mod tests;
