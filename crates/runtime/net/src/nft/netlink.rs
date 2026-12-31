//! Netfilter netlink framing: a message is a 16-byte netlink header, the 4-byte netfilter
//! header, then attributes, each padded to 4 bytes. Lengths and types are in the host's byte
//! order; nf_tables integers inside attributes are big-endian.

/// The netlink header's length.
pub const NLMSG_HEADER: usize = 16;

/// The netfilter header's length.
pub const NFGEN_HEADER: usize = 4;

/// `NLMSG_ERROR`.
pub const NLMSG_ERROR: u16 = 2;
/// `NLMSG_DONE`.
pub const NLMSG_DONE: u16 = 3;

/// `NLM_F_REQUEST`.
pub const NLM_F_REQUEST: u16 = 0x1;
/// `NLM_F_MULTI`.
pub const NLM_F_MULTI: u16 = 0x2;
/// `NLM_F_ACK`.
pub const NLM_F_ACK: u16 = 0x4;
/// `NLM_F_DUMP` (`NLM_F_ROOT | NLM_F_MATCH`).
pub const NLM_F_DUMP: u16 = 0x300;
/// `NLM_F_CREATE`.
pub const NLM_F_CREATE: u16 = 0x400;
/// `NLM_F_APPEND`.
pub const NLM_F_APPEND: u16 = 0x800;

/// `NLA_F_NESTED`.
pub const NLA_F_NESTED: u16 = 0x8000;

/// `NFNL_MSG_BATCH_BEGIN`.
pub const NFNL_MSG_BATCH_BEGIN: u16 = 0x10;
/// `NFNL_MSG_BATCH_END`.
pub const NFNL_MSG_BATCH_END: u16 = 0x11;

/// `NFNL_SUBSYS_CTNETLINK`.
pub const NFNL_SUBSYS_CTNETLINK: u16 = 1;
/// `NFNL_SUBSYS_NFTABLES`.
pub const NFNL_SUBSYS_NFTABLES: u16 = 10;

/// `AF_UNSPEC`.
pub const AF_UNSPEC: u8 = 0;
/// `AF_INET`.
pub const AF_INET: u8 = 2;
/// `AF_INET6`.
pub const AF_INET6: u8 = 10;

/// Rounds a length up to the attribute alignment.
pub const fn align(length: usize) -> usize {
    (length + 3) & !3
}

/// A buffer of netlink attributes with nesting.
#[derive(Clone, Debug, Default)]
pub struct Attrs {
    buf: Vec<u8>,
    open: Vec<usize>,
}

impl Attrs {
    /// An empty buffer.
    pub fn new() -> Self {
        Attrs::default()
    }

    /// Adds an attribute of raw bytes.
    pub fn bytes(&mut self, kind: u16, value: &[u8]) -> &mut Self {
        let length = 4 + value.len();
        // An attribute's length fits 16 bits: the encoder keeps messages far below 64 KiB.
        self.buf.extend_from_slice(&(length as u16).to_ne_bytes());
        self.buf.extend_from_slice(&kind.to_ne_bytes());
        self.buf.extend_from_slice(value);
        self.pad();
        self
    }

    /// Adds a NUL-terminated string.
    pub fn strz(&mut self, kind: u16, value: &str) -> &mut Self {
        let mut bytes = Vec::with_capacity(value.len() + 1);
        bytes.extend_from_slice(value.as_bytes());
        bytes.push(0);
        self.bytes(kind, &bytes)
    }

    /// Adds a u8.
    pub fn u8(&mut self, kind: u16, value: u8) -> &mut Self {
        self.bytes(kind, &[value])
    }

    /// Adds a big-endian u16.
    pub fn be16(&mut self, kind: u16, value: u16) -> &mut Self {
        self.bytes(kind, &value.to_be_bytes())
    }

    /// Adds a big-endian u32.
    pub fn be32(&mut self, kind: u16, value: u32) -> &mut Self {
        self.bytes(kind, &value.to_be_bytes())
    }

    /// Adds a host-order u32.
    pub fn ne32(&mut self, kind: u16, value: u32) -> &mut Self {
        self.bytes(kind, &value.to_ne_bytes())
    }

    /// Adds a big-endian u64.
    pub fn be64(&mut self, kind: u16, value: u64) -> &mut Self {
        self.bytes(kind, &value.to_be_bytes())
    }

    /// Opens a nested attribute; close it with [`Attrs::end`].
    pub fn begin(&mut self, kind: u16) -> &mut Self {
        self.open.push(self.buf.len());
        self.buf.extend_from_slice(&[0, 0]);
        self.buf
            .extend_from_slice(&(kind | NLA_F_NESTED).to_ne_bytes());
        self
    }

    /// Closes the innermost nested attribute.
    pub fn end(&mut self) -> &mut Self {
        if let Some(start) = self.open.pop() {
            // A nest's length fits 16 bits: the encoder keeps messages far below 64 KiB.
            let length = (self.buf.len() - start) as u16;
            self.buf[start..start + 2].copy_from_slice(&length.to_ne_bytes());
        }
        self
    }

    /// Appends attributes encoded elsewhere.
    pub fn raw(&mut self, attrs: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(attrs);
        self
    }

    fn pad(&mut self) {
        while !self.buf.len().is_multiple_of(4) {
            self.buf.push(0);
        }
    }

    /// The encoded attributes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    /// The encoded length so far.
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// Whether nothing is encoded.
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }
}

/// One netfilter message: its header and attributes.
pub fn message(
    subsystem: u16,
    kind: u16,
    flags: u16,
    sequence: u32,
    family: u8,
    res_id: u16,
    attrs: &[u8],
) -> Vec<u8> {
    let length = NLMSG_HEADER + NFGEN_HEADER + attrs.len();
    let mut out = Vec::with_capacity(length);
    // A message's length fits 32 bits.
    out.extend_from_slice(&(length as u32).to_ne_bytes());
    out.extend_from_slice(&((subsystem << 8) | kind).to_ne_bytes());
    out.extend_from_slice(&flags.to_ne_bytes());
    out.extend_from_slice(&sequence.to_ne_bytes());
    out.extend_from_slice(&0u32.to_ne_bytes());
    out.push(family);
    out.push(0);
    out.extend_from_slice(&res_id.to_be_bytes());
    out.extend_from_slice(attrs);
    out
}

/// A message of a netlink family without the netfilter header (sock_diag): the netlink header
/// and the payload.
pub fn raw_message(kind: u16, flags: u16, sequence: u32, payload: &[u8]) -> Vec<u8> {
    let length = NLMSG_HEADER + payload.len();
    let mut out = Vec::with_capacity(length);
    // A message's length fits 32 bits.
    out.extend_from_slice(&(length as u32).to_ne_bytes());
    out.extend_from_slice(&kind.to_ne_bytes());
    out.extend_from_slice(&flags.to_ne_bytes());
    out.extend_from_slice(&sequence.to_ne_bytes());
    out.extend_from_slice(&0u32.to_ne_bytes());
    out.extend_from_slice(payload);
    out
}

/// Writes a message's sequence number.
pub fn set_sequence(message: &mut [u8], sequence: u32) {
    if let Some(field) = message.get_mut(8..12) {
        field.copy_from_slice(&sequence.to_ne_bytes());
    }
}

/// Asks for the acknowledgement of `message`, or for none: the kernel tells of a message that it
/// refuses either way.
pub fn set_acknowledged(message: &mut [u8], asks: bool) {
    let flags = message.get(6..8).and_then(|field| field.try_into().ok());
    let Some(flags) = flags.map(u16::from_ne_bytes) else {
        return;
    };
    let flags = if asks {
        flags | NLM_F_ACK
    } else {
        flags & !NLM_F_ACK
    };
    message[6..8].copy_from_slice(&flags.to_ne_bytes());
}

/// A batch delimiter: `NFNL_MSG_BATCH_BEGIN` or `NFNL_MSG_BATCH_END` for nf_tables.
pub fn batch_delimiter(kind: u16, sequence: u32) -> Vec<u8> {
    let length = NLMSG_HEADER + NFGEN_HEADER;
    let mut out = Vec::with_capacity(length);
    out.extend_from_slice(&(length as u32).to_ne_bytes());
    out.extend_from_slice(&kind.to_ne_bytes());
    out.extend_from_slice(&NLM_F_REQUEST.to_ne_bytes());
    out.extend_from_slice(&sequence.to_ne_bytes());
    out.extend_from_slice(&0u32.to_ne_bytes());
    out.push(AF_UNSPEC);
    out.push(0);
    out.extend_from_slice(&NFNL_SUBSYS_NFTABLES.to_be_bytes());
    out
}

/// One message of a datagram the kernel sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Received<'a> {
    /// The message type.
    pub kind: u16,
    /// Its flags.
    pub flags: u16,
    /// Its sequence number.
    pub sequence: u32,
    /// Everything after the netlink header.
    pub payload: &'a [u8],
}

/// Splits a datagram into its messages; `None` where a length is malformed.
pub fn split(mut datagram: &[u8]) -> Option<Vec<Received<'_>>> {
    let mut out = Vec::new();
    while datagram.len() >= NLMSG_HEADER {
        let length = u32::from_ne_bytes(datagram[0..4].try_into().ok()?) as usize;
        if length < NLMSG_HEADER || length > datagram.len() {
            return None;
        }
        out.push(Received {
            kind: u16::from_ne_bytes(datagram[4..6].try_into().ok()?),
            flags: u16::from_ne_bytes(datagram[6..8].try_into().ok()?),
            sequence: u32::from_ne_bytes(datagram[8..12].try_into().ok()?),
            payload: &datagram[NLMSG_HEADER..length],
        });
        datagram = &datagram[align(length).min(datagram.len())..];
    }
    Some(out)
}

/// The errno an `NLMSG_ERROR` carries (0 for an acknowledgement), as a positive number.
pub fn error_code(payload: &[u8]) -> Option<i32> {
    let code = i32::from_ne_bytes(payload.get(..4)?.try_into().ok()?);
    Some(code.saturating_neg())
}

/// One attribute of a received message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attr<'a> {
    /// The type, without the nested and byte-order flags.
    pub kind: u16,
    /// The value.
    pub value: &'a [u8],
}

impl Attr<'_> {
    /// A big-endian u16 value.
    pub fn be16(&self) -> Option<u16> {
        Some(u16::from_be_bytes(self.value.get(..2)?.try_into().ok()?))
    }

    /// A big-endian u32 value.
    pub fn be32(&self) -> Option<u32> {
        Some(u32::from_be_bytes(self.value.get(..4)?.try_into().ok()?))
    }

    /// A big-endian u64 value.
    pub fn be64(&self) -> Option<u64> {
        Some(u64::from_be_bytes(self.value.get(..8)?.try_into().ok()?))
    }

    /// A host-order u32 value.
    pub fn ne32(&self) -> Option<u32> {
        Some(u32::from_ne_bytes(self.value.get(..4)?.try_into().ok()?))
    }

    /// A u8 value.
    pub fn u8(&self) -> Option<u8> {
        self.value.first().copied()
    }

    /// A string value without its NUL.
    pub fn str(&self) -> Option<&str> {
        let end = self
            .value
            .iter()
            .position(|b| *b == 0)
            .unwrap_or(self.value.len());
        std::str::from_utf8(&self.value[..end]).ok()
    }
}

/// Parses attributes; `None` where a length is malformed.
pub fn attrs(mut bytes: &[u8]) -> Option<Vec<Attr<'_>>> {
    let mut out = Vec::new();
    while bytes.len() >= 4 {
        let length = usize::from(u16::from_ne_bytes(bytes[0..2].try_into().ok()?));
        let kind = u16::from_ne_bytes(bytes[2..4].try_into().ok()?) & 0x3fff;
        if length < 4 || length > bytes.len() {
            return None;
        }
        out.push(Attr {
            kind,
            value: &bytes[4..length],
        });
        bytes = &bytes[align(length).min(bytes.len())..];
    }
    Some(out)
}

/// The first attribute of a kind.
pub fn find<'a>(attrs: &[Attr<'a>], kind: u16) -> Option<Attr<'a>> {
    attrs.iter().find(|attr| attr.kind == kind).copied()
}

#[cfg(test)]
#[path = "netlink.test.rs"]
mod tests;
