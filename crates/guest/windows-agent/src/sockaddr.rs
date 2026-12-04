//! The VirtIO Winsock provider's address: Windows' 12-byte `SOCKADDR_VM` (a family, a reserved
//! half word, the port and the CID, little-endian), against Linux's 16 bytes. The agent serves
//! only the host's CID.

use agentrun_guest_wire::transport::HOST_CID;

/// The size of a `SOCKADDR_VM`.
pub const SOCKADDR_VM_BYTES: usize = 12;

/// The CID a listener binds: any.
pub const CID_ANY: u32 = u32::MAX;

/// The address family the provider registers where it names none: Linux's `AF_VSOCK`.
pub const DEFAULT_FAMILY: u16 = 40;

/// A vsock address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VsockAddress {
    /// The provider's address family.
    pub family: u16,
    /// The port.
    pub port: u32,
    /// The context ID.
    pub cid: u32,
}

impl VsockAddress {
    /// The address a listener on `port` binds.
    pub fn listener(family: u16, port: u32) -> VsockAddress {
        VsockAddress {
            family,
            port,
            cid: CID_ANY,
        }
    }

    /// The address's 12 bytes.
    pub fn encode(&self) -> [u8; SOCKADDR_VM_BYTES] {
        let mut bytes = [0u8; SOCKADDR_VM_BYTES];
        bytes[0..2].copy_from_slice(&self.family.to_le_bytes());
        bytes[4..8].copy_from_slice(&self.port.to_le_bytes());
        bytes[8..12].copy_from_slice(&self.cid.to_le_bytes());
        bytes
    }

    /// Reads an address the provider wrote: exactly 12 bytes of family `family`.
    pub fn decode(family: u16, bytes: &[u8]) -> Option<VsockAddress> {
        let bytes: &[u8; SOCKADDR_VM_BYTES] = bytes.try_into().ok()?;
        let read_u32 = |at: usize| {
            let mut word = [0u8; 4];
            word.copy_from_slice(&bytes[at..at + 4]);
            u32::from_le_bytes(word)
        };
        let address = VsockAddress {
            family: u16::from_le_bytes([bytes[0], bytes[1]]),
            port: read_u32(4),
            cid: read_u32(8),
        };
        (address.family == family).then_some(address)
    }

    /// Whether the peer is the host, the only peer the agent serves: a guest process reaching
    /// the agent through the loopback transport is closed at once.
    pub fn is_host(&self) -> bool {
        self.cid == HOST_CID
    }
}

/// Whether a Winsock protocol's name is the VirtIO socket provider's.
pub fn is_vsock_provider(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("vsock")
        || name.contains("viosock")
        || (name.contains("virtio") && name.contains("socket"))
}

#[cfg(test)]
#[path = "sockaddr.test.rs"]
mod tests;
