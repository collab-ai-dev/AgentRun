//! The vsock transport: the guest's CID and ports, the peer check, and the hybrid vsock line a
//! host client writes on the VMM's Unix socket before the stream is the guest's.
//!
//! A host client connects to the VMM's socket `vms/<id>/vsock.sock`, writes `CONNECT <port>\n`
//! ([`connect_line`]) and reads `OK <host port>\n` ([`parse_connect_reply`]); every byte after
//! that line is the guest port's stream. A VMM reads the line ([`parse_connect_line`]) and
//! answers [`connect_reply`], or closes the socket where it cannot reach the port. The node opens
//! no listener for a connection the guest initiates.

use crate::error::{Error, LineSnafu};

/// The guest's CID: every VM has its own VMM and its own vsock space.
pub const GUEST_CID: u32 = 3;

/// The host's CID, the only peer the agent serves.
pub const HOST_CID: u32 = 2;

/// The agent wire's port.
pub const AGENT_PORT: u32 = 1024;

/// The port-forward line protocol's port.
pub const FORWARD_PORT: u32 = 1025;

/// The management port: only the node dials it, and the public relay never selects it. The Linux
/// agent serves the whole wire there, with places that no client can take. An agent that is a
/// service of its system (Windows, macOS) takes its binding there and nothing else.
pub const MANAGEMENT_PORT: u32 = 1026;

/// The connections to the agent port that take every class of work.
pub const AGENT_CONNECTIONS: usize = 64;

/// The agent streams of its clients that a node opens to one guest at once. The places it leaves
/// serve what the node asks of a guest on a client's behalf, such as a desktop's picture.
pub const CLIENT_STREAMS: u32 = 60;

/// The VMM's hybrid vsock socket, relative to the VM's run directory.
pub const VSOCK_SOCKET: &str = "vsock.sock";

/// The longest answer line a VMM writes to a `CONNECT`, newline included.
pub const MAX_CONNECT_REPLY_BYTES: usize = 32;

/// The longest `CONNECT` line a VMM reads, newline included.
pub const MAX_CONNECT_LINE_BYTES: usize = 32;

/// The line that asks the VMM for a stream to guest port `port`.
pub fn connect_line(port: u32) -> String {
    format!("CONNECT {port}\n")
}

/// Reads a host client's `CONNECT` line, its newline included, as a VMM does: answers the guest
/// port it names.
pub fn parse_connect_line(line: &[u8]) -> Result<u32, Error> {
    if line.len() > MAX_CONNECT_LINE_BYTES {
        return refuse(line, "longer than a connect line");
    }
    let Some(text) = line.strip_suffix(b"\n") else {
        return refuse(line, "a connect line ends with a newline");
    };
    let Some(port) = text.strip_prefix(b"CONNECT ") else {
        return refuse(line, "a connect line starts with CONNECT");
    };
    match decimal_u32(port) {
        Some(port) => Ok(port),
        None => refuse(line, "the guest port is not a decimal number"),
    }
}

/// The VMM's answer to a `CONNECT` it serves: the host-side port of the stream.
pub fn connect_reply(host_port: u32) -> String {
    format!("OK {host_port}\n")
}

/// Reads the VMM's answer to a `CONNECT`, its newline included: answers the host-side port the
/// VMM names in `OK <port>\n`.
pub fn parse_connect_reply(line: &[u8]) -> Result<u32, Error> {
    if line.len() > MAX_CONNECT_REPLY_BYTES {
        return refuse(line, "longer than a connect reply");
    }
    let Some(text) = line.strip_suffix(b"\n") else {
        return refuse(line, "a connect reply ends with a newline");
    };
    let Some(port) = text.strip_prefix(b"OK ") else {
        return refuse(line, "the VMM did not answer OK");
    };
    match decimal_u32(port) {
        Some(port) => Ok(port),
        None => refuse(line, "the host port is not a decimal number"),
    }
}

/// One to ten decimal digits that fit a u32.
fn decimal_u32(digits: &[u8]) -> Option<u32> {
    if digits.is_empty() || digits.len() > 10 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

fn refuse<T>(line: &[u8], reason: &'static str) -> Result<T, Error> {
    LineSnafu {
        line: String::from_utf8_lossy(line).into_owned(),
        reason,
    }
    .fail()
}

#[cfg(test)]
#[path = "transport.test.rs"]
mod tests;
