//! The X.224 connection request and confirm the gateway relays, and the one thing it checks in
//! them: network-level authentication.
//!
//! A TPKT (version 3, a 16-bit length) carries one X.224 TPDU: its length indicator, its code
//! (`0xE0` a request, `0xD0` a confirm), two references and a class, then for a request an
//! optional cookie line and an RDP negotiation request, for a confirm an RDP negotiation response
//! or failure.

use std::io;

use tokio::io::{AsyncRead, AsyncReadExt};

/// TLS.
pub const PROTOCOL_SSL: u32 = 0x1;
/// CredSSP: network-level authentication.
pub const PROTOCOL_HYBRID: u32 = 0x2;
/// CredSSP with the early user authorization result.
pub const PROTOCOL_HYBRID_EX: u32 = 0x8;

/// The protocols that carry network-level authentication.
const NLA: u32 = PROTOCOL_HYBRID | PROTOCOL_HYBRID_EX;

const TPKT_HEADER: usize = 4;
/// The TPKT header, the length indicator, the code, two references and the class.
const FIXED: usize = 11;
const CONNECTION_REQUEST: u8 = 0xe0;
const CONNECTION_CONFIRM: u8 = 0xd0;
const NEG_REQUEST: u8 = 0x01;
const NEG_RESPONSE: u8 = 0x02;
const NEG_FAILURE: u8 = 0x03;
const NEG_LENGTH: usize = 8;
const CORRELATION_INFO_PRESENT: u8 = 0x08;
const CORRELATION_INFO: u8 = 0x06;
const CORRELATION_LENGTH: usize = 36;
const COOKIE: &[u8] = b"Cookie: ";

/// Why an X.224 PDU is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum X224Refusal {
    /// It is not one well-formed TPKT with an X.224 TPDU of the expected kind.
    Malformed,
    /// It does not carry network-level authentication.
    NoNla,
    /// The guest refused the negotiation with this failure code.
    Failure(u32),
}

/// What a connection request asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectionRequest {
    /// The protocols requested.
    pub requested_protocols: u32,
}

/// What a connection confirm selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectionConfirm {
    /// The protocol selected.
    pub selected_protocol: u32,
}

fn u16_be(bytes: &[u8]) -> usize {
    usize::from(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn u32_le(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

/// The variable part of one TPKT holding an X.224 TPDU of `code`.
fn variable(pdu: &[u8], code: u8) -> Result<&[u8], X224Refusal> {
    if pdu.len() < FIXED || pdu[0] != 3 || pdu[1] != 0 || u16_be(&pdu[2..4]) != pdu.len() {
        return Err(X224Refusal::Malformed);
    }
    if usize::from(pdu[4]) != pdu.len() - TPKT_HEADER - 1 || pdu[5] & 0xf0 != code {
        return Err(X224Refusal::Malformed);
    }
    Ok(&pdu[FIXED..])
}

/// Checks a browser's connection request: well formed, and asking for network-level
/// authentication (protocol flag 2 or 8).
pub fn check_request(pdu: &[u8]) -> Result<ConnectionRequest, X224Refusal> {
    let mut rest = variable(pdu, CONNECTION_REQUEST)?;
    if rest.starts_with(COOKIE) {
        let end = rest
            .windows(2)
            .position(|pair| pair == b"\r\n")
            .ok_or(X224Refusal::Malformed)?;
        rest = &rest[end + 2..];
    }
    if rest.is_empty() {
        // Standard RDP security: no negotiation, no NLA.
        return Err(X224Refusal::NoNla);
    }
    if rest.len() < NEG_LENGTH || rest[0] != NEG_REQUEST || usize::from(rest[2]) != NEG_LENGTH {
        return Err(X224Refusal::Malformed);
    }
    if rest[3] != 0 {
        return Err(X224Refusal::Malformed);
    }
    let flags = rest[1];
    let requested_protocols = u32_le(&rest[4..8]);
    let after = &rest[NEG_LENGTH..];
    let correlation_ok = if flags & CORRELATION_INFO_PRESENT != 0 {
        after.len() == CORRELATION_LENGTH
            && after[0] == CORRELATION_INFO
            && usize::from(u16::from_le_bytes([after[2], after[3]])) == CORRELATION_LENGTH
    } else {
        after.is_empty()
    };
    if !correlation_ok {
        return Err(X224Refusal::Malformed);
    }
    if requested_protocols & NLA == 0 {
        return Err(X224Refusal::NoNla);
    }
    Ok(ConnectionRequest {
        requested_protocols,
    })
}

/// Checks the guest's connection confirm: well formed, and selecting a network-level
/// authentication protocol the browser requested.
pub fn check_confirm(
    pdu: &[u8],
    request: ConnectionRequest,
) -> Result<ConnectionConfirm, X224Refusal> {
    let rest = variable(pdu, CONNECTION_CONFIRM)?;
    if rest.is_empty() {
        return Err(X224Refusal::NoNla);
    }
    if rest.len() != NEG_LENGTH || usize::from(rest[2]) != NEG_LENGTH || rest[3] != 0 {
        return Err(X224Refusal::Malformed);
    }
    let value = u32_le(&rest[4..8]);
    match rest[0] {
        NEG_RESPONSE => {
            let nla = value == PROTOCOL_HYBRID || value == PROTOCOL_HYBRID_EX;
            if !nla || request.requested_protocols & value == 0 {
                return Err(X224Refusal::NoNla);
            }
            Ok(ConnectionConfirm {
                selected_protocol: value,
            })
        }
        NEG_FAILURE => Err(X224Refusal::Failure(value)),
        _ => Err(X224Refusal::Malformed),
    }
}

/// Reads one TPKT of at most `limit` bytes.
pub async fn read_tpkt<R: AsyncRead + Unpin>(reader: &mut R, limit: usize) -> io::Result<Vec<u8>> {
    let mut header = [0u8; TPKT_HEADER];
    reader.read_exact(&mut header).await?;
    let len = u16_be(&header[2..4]);
    if header[0] != 3 || header[1] != 0 || len < FIXED || len > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not a TPKT within the handshake bound",
        ));
    }
    let mut pdu = vec![0u8; len];
    pdu[..TPKT_HEADER].copy_from_slice(&header);
    reader.read_exact(&mut pdu[TPKT_HEADER..]).await?;
    Ok(pdu)
}

#[cfg(test)]
#[path = "x224.test.rs"]
mod tests;
