//! Host-wide names. They derive from the node ID, stable across restarts, so a restarted control
//! process finds the hub its live guests are in and the tables they are bound into.

use std::fmt;

use agentrun_identity::{NodeId, SandboxId, base36, link};

use crate::error::{InvalidNameSnafu, Result};

/// The longest interface name, without its NUL.
pub const IFNAME_MAX: usize = 15;

/// The hub's end of the uplink.
pub const UPLINK_HUB: &str = "hup";

/// The steer device in the hub.
pub const STEER: &str = "steer0";

/// The hub's loopback.
pub const LOOPBACK: &str = "lo";

/// The hub tag: three base-36 characters hashed from the node ID. Every host-wide link name of a
/// node carries it; two nodes on one host whose tags agree cannot share the host.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HubTag([u8; 3]);

impl HubTag {
    /// The tag of `node`.
    pub fn of(node: &NodeId) -> Self {
        let digest = link::hub_tag(node);
        let mut head = [0u8; 8];
        head.copy_from_slice(&digest[..8]);
        let mut value = u64::from_be_bytes(head) % 36u64.pow(3);
        let mut out = [b'0'; 3];
        for slot in out.iter_mut().rev() {
            // The remainder is below 36.
            *slot = base36::ALPHABET[(value % 36) as usize];
            value /= 36;
        }
        HubTag(out)
    }

    /// The tag as text.
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl fmt::Display for HubTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for HubTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HubTag({})", self.as_str())
    }
}

/// An interface name: 1 to 15 bytes of printable ASCII other than `/`, `:` and white space.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IfName(String);

impl IfName {
    /// Checks `text` as an interface name.
    pub fn new(text: impl Into<String>) -> Result<Self> {
        let text = text.into();
        let ok = !text.is_empty()
            && text.len() <= IFNAME_MAX
            && text != "."
            && text != ".."
            && text
                .bytes()
                .all(|b| b.is_ascii_graphic() && b != b'/' && b != b':');
        snafu::ensure!(
            ok,
            InvalidNameSnafu {
                reason: format!("{text:?} is not an interface name"),
            }
        );
        Ok(IfName(text))
    }

    /// The name as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The name as an nf_tables `ifname` key: 16 bytes, zero-padded.
    pub fn key(&self) -> [u8; 16] {
        let mut key = [0u8; 16];
        key[..self.0.len()].copy_from_slice(self.0.as_bytes());
        key
    }
}

impl fmt::Display for IfName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for IfName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "IfName({})", self.0)
    }
}

/// What an uplink's root end has after the tag, which makes its name as long as a name may be.
const UPLINK_PADDING: &str = "0000000000";

/// The hub that the root end `link` leads to, where its name is that of a node's uplink.
pub fn hub_of_uplink(link: &str) -> Option<String> {
    let tag = link.strip_prefix("av")?.strip_suffix(UPLINK_PADDING)?;
    (tag.len() == 3 && tag.bytes().all(|b| base36::ALPHABET.contains(&b)))
        .then(|| format!("arhub-{tag}"))
}

/// Every host-wide name of one node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostNames {
    node: NodeId,
    tag: HubTag,
}

impl HostNames {
    /// The names of `node`.
    pub fn new(node: NodeId) -> Self {
        let tag = HubTag::of(&node);
        HostNames { node, tag }
    }

    /// The node.
    pub fn node(&self) -> &NodeId {
        &self.node
    }

    /// The hub tag.
    pub fn tag(&self) -> HubTag {
        self.tag
    }

    /// The hub's namespace: `arhub-<tag>`.
    pub fn hub(&self) -> String {
        format!("arhub-{}", self.tag)
    }

    /// The empty namespace every VMM runs in: `ariso-<tag>`.
    pub fn isolated_namespace(&self) -> String {
        format!("ariso-{}", self.tag)
    }

    /// The uplink's root end: `av<tag>0000000000`.
    pub fn uplink_root(&self) -> IfName {
        IfName(format!("av{}{UPLINK_PADDING}", self.tag))
    }

    /// The prefix of the uplink's root end, which the policy table matches as a wildcard.
    pub fn uplink_prefix(&self) -> String {
        format!("av{}", self.tag)
    }

    /// The prefix of every TAP of the node, which the hub's rules match as a wildcard.
    pub fn tap_prefix(&self) -> String {
        format!("at{}", self.tag)
    }

    /// The node's policy table: `ar_policy_<node id>`.
    pub fn policy_table(&self) -> String {
        format!("{POLICY_TABLE_PREFIX}{}", self.node)
    }

    /// The node's claim table: `ar_marks_<node id>`.
    pub fn claim_table(&self) -> String {
        format!("{CLAIM_TABLE_PREFIX}{}", self.node)
    }

    /// The TAP of a stocked slot, hashed from its stock name.
    pub fn stock_tap(&self, stock_name: &str) -> IfName {
        let digest = link::stock_tap(&self.node, stock_name);
        self.tap(&digest)
    }

    /// The TAP of a create's own slot, hashed from the sandbox and its generation.
    pub fn sandbox_tap(&self, sandbox: &SandboxId, generation: u64) -> IfName {
        let digest = link::sandbox_tap(&self.node, sandbox, generation);
        self.tap(&digest)
    }

    fn tap(&self, digest: &[u8; 32]) -> IfName {
        IfName(format!("at{}{}", self.tag, hex::encode(&digest[..5])))
    }

    /// Whether `name` is a TAP of this node.
    pub fn is_tap(&self, name: &str) -> bool {
        name.len() == IFNAME_MAX
            && name.starts_with(&self.tap_prefix())
            && name[5..]
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }

    /// The policy or claim table of another node in `tables` whose node derives this node's tag:
    /// each node's wildcards would drop the other's traffic, so this node refuses to start. A node
    /// that is starting has its claim table alone yet.
    pub fn tag_conflict<'a>(&self, tables: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
        tables.into_iter().find(|table| {
            table
                .strip_prefix(POLICY_TABLE_PREFIX)
                .or_else(|| table.strip_prefix(CLAIM_TABLE_PREFIX))
                .filter(|node| *node != self.node.as_str())
                .and_then(|node| NodeId::parse(node).ok())
                .is_some_and(|node| HubTag::of(&node) == self.tag)
        })
    }
}

/// The prefix of every node's policy table.
pub const POLICY_TABLE_PREFIX: &str = "ar_policy_";

/// The prefix of every node's claim table.
pub const CLAIM_TABLE_PREFIX: &str = "ar_marks_";

#[cfg(test)]
#[path = "names.test.rs"]
mod tests;
