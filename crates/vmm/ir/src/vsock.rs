//! What the vsock device of one VM carries.

/// The most connections of one device, which is the same constant of both VMMs. Every session of a
/// sandbox through the ingress is one, and so is every connection of the node to the agent.
pub const VSOCK_CONNECTIONS: u32 = 1_023;

/// The connections that no session takes: the node still reaches the agent of a sandbox whose
/// clients took all of theirs, to probe it, to run its hooks and to capture it.
pub const VSOCK_NODE_CONNECTIONS: u32 = 64;

/// The most sessions one sandbox may be given.
pub const VSOCK_SESSIONS: u32 = VSOCK_CONNECTIONS - VSOCK_NODE_CONNECTIONS;
