//! The link of a guest whose agent sets the network itself: what it knows of its NIC beside the
//! request that carries the addresses.

/// The MAC of the one NIC that the node gives a guest. A guest may have other adapters, which a
/// tenant installed: the agent sets the network on this one.
pub const GUEST_MAC: [u8; 6] = [0x02, 0x53, 0x42, 0x00, 0x00, 0x02];
