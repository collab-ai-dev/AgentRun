//! The maker's wire: the messages between the sentry and its maker (its broker or the
//! launcher's factory), little-endian, one message a request or answer, descriptors beside it.

/// `MAKE`: a network namespace's helper.
pub const MAKE: [u8; 4] = *b"mkns";
/// A copy of a mount.
pub const COPY: [u8; 4] = *b"cpmt";
/// A change of a mount's attributes.
pub const CHANGE: [u8; 4] = *b"atmt";
/// The attributes a mount request may set or clear: read-only and noexec.
pub const CHANGEABLE: u32 = 0x9;
/// The attributes every mount the broker makes or changes takes: `nosuid` and `nodev`.
pub const ALWAYS_SET: u32 = 0x6;
/// The largest message.
pub const MAX_MESSAGE: usize = 4096;
/// Descriptors a sender puts beside a message at most.
pub const MAX_SENT_FDS: usize = 3;
/// Descriptors a receiver keeps room for.
pub const RECEIVE_FDS: usize = 16;

/// A mount request: 12 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MountRequest {
    /// A copy (else a change).
    pub copy: bool,
    pub set: u32,
    pub clear: u32,
}

impl MountRequest {
    /// The 12 bytes; `None` for attributes outside `0x9` or a bit in both sets.
    pub fn encode(&self) -> Option<[u8; 12]> {
        if (self.set | self.clear) & !CHANGEABLE != 0 || self.set & self.clear != 0 {
            return None;
        }
        let mut b = [0u8; 12];
        b[..4].copy_from_slice(if self.copy { &COPY } else { &CHANGE });
        b[4..8].copy_from_slice(&self.set.to_le_bytes());
        b[8..12].copy_from_slice(&self.clear.to_le_bytes());
        Some(b)
    }

    /// A message of 12 bytes with a known code and good attributes.
    pub fn decode(msg: &[u8]) -> Option<MountRequest> {
        let b: &[u8; 12] = msg.try_into().ok()?;
        let copy = match [b[0], b[1], b[2], b[3]] {
            COPY => true,
            CHANGE => false,
            _ => return None,
        };
        let set = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
        let clear = u32::from_le_bytes([b[8], b[9], b[10], b[11]]);
        let r = MountRequest { copy, set, clear };
        r.encode().map(|_| r)
    }

    /// The descriptors beside it: the mount namespace, then two for a copy, one for a change.
    pub fn descriptors(&self) -> usize {
        if self.copy { 3 } else { 2 }
    }
}

/// A tmpfs request's operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TmpfsOp {
    Mount,
    Unmount,
    Reconfigure,
}

impl TmpfsOp {
    fn code(self) -> [u8; 4] {
        match self {
            TmpfsOp::Mount => *b"mktm",
            TmpfsOp::Unmount => *b"umtm",
            TmpfsOp::Reconfigure => *b"rctm",
        }
    }
}

/// The time modes of a tmpfs mount's attributes.
pub const TIME_MODES: [u32; 6] = [0, 0x10, 0x20, 0x80, 0x90, 0xA0];
/// The option keys a tmpfs request takes.
pub const TMPFS_KEYS: [&str; 18] = [
    "size",
    "nr_blocks",
    "nr_inodes",
    "mode",
    "uid",
    "gid",
    "huge",
    "mpol",
    "inode32",
    "inode64",
    "noswap",
    "quota",
    "usrquota",
    "grpquota",
    "usrquota_block_hardlimit",
    "usrquota_inode_hardlimit",
    "grpquota_block_hardlimit",
    "grpquota_inode_hardlimit",
];

/// A tmpfs request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TmpfsRequest {
    pub op: TmpfsOp,
    pub attrs: u32,
    /// 1 to 64 of `[A-Za-z0-9_-]`; the mount is `/scratch/<name>`.
    pub name: String,
    /// Comma-separated `key` or `key=value`.
    pub options: String,
}

impl TmpfsRequest {
    fn valid(&self) -> bool {
        let name_ok = (1..=64).contains(&self.name.len())
            && self
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        let attrs_ok = match self.op {
            TmpfsOp::Mount => TIME_MODES.contains(&(self.attrs & !0x9)),
            TmpfsOp::Unmount | TmpfsOp::Reconfigure => self.attrs == 0,
        };
        let options_ok = self.options.split(',').filter(|p| !p.is_empty()).all(|p| {
            let key = p.split_once('=').map_or(p, |(k, _)| k);
            TMPFS_KEYS.contains(&key)
                || (self.op == TmpfsOp::Reconfigure && (p == "ro" || p == "rw"))
        });
        name_ok && attrs_ok && options_ok
    }

    /// The message; `None` for a request a receiver would refuse.
    pub fn encode(&self) -> Option<Vec<u8>> {
        if !self.valid() {
            return None;
        }
        let mut b = Vec::with_capacity(10 + self.name.len() + self.options.len());
        b.extend_from_slice(&self.op.code());
        b.extend_from_slice(&self.attrs.to_le_bytes());
        b.extend_from_slice(&(self.name.len() as u16).to_le_bytes());
        b.extend_from_slice(self.name.as_bytes());
        b.extend_from_slice(self.options.as_bytes());
        (b.len() <= MAX_MESSAGE).then_some(b)
    }

    /// A message of 10 to 4,096 bytes whose name ends inside it.
    pub fn decode(msg: &[u8]) -> Option<TmpfsRequest> {
        if msg.len() < 10 || msg.len() > MAX_MESSAGE {
            return None;
        }
        let op = match &msg[..4] {
            b"mktm" => TmpfsOp::Mount,
            b"umtm" => TmpfsOp::Unmount,
            b"rctm" => TmpfsOp::Reconfigure,
            _ => return None,
        };
        let attrs = u32::from_le_bytes([msg[4], msg[5], msg[6], msg[7]]);
        let n = usize::from(u16::from_le_bytes([msg[8], msg[9]]));
        let name = std::str::from_utf8(msg.get(10..10 + n)?).ok()?.to_owned();
        let options = std::str::from_utf8(&msg[10 + n..]).ok()?.to_owned();
        let r = TmpfsRequest {
            op,
            attrs,
            name,
            options,
        };
        r.valid().then_some(r)
    }
}

/// The operation of a socket request to a helper.
pub const SOCKET_REQUEST: u32 = 1;
/// Helpers a broker keeps alive at most.
pub const MAX_HELPERS: usize = 64;
/// How long an answer of its maker or of a helper takes before the sentry says so in its log.
pub const LATE_ANSWER_NS: u64 = 10_000_000_000;

/// A socket request: 16 bytes, the operation then family, type and protocol.
pub fn socket_request(family: i32, ty: i32, protocol: i32) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..4].copy_from_slice(&SOCKET_REQUEST.to_le_bytes());
    b[4..8].copy_from_slice(&(family as u32).to_le_bytes());
    b[8..12].copy_from_slice(&(ty as u32).to_le_bytes());
    b[12..].copy_from_slice(&(protocol as u32).to_le_bytes());
    b
}

/// Reads a socket request: (family, type, protocol); another message is none.
pub fn read_socket_request(b: &[u8]) -> Option<(i32, i32, i32)> {
    if b.len() != 16 || b[..4] != SOCKET_REQUEST.to_le_bytes() {
        return None;
    }
    let v = |i: usize| i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    Some((v(4), v(8), v(12)))
}

/// Whether a helper makes a socket of this kind: IPv4 and IPv6 stream (protocol 0 or 6) and
/// datagram (0 or 17), netlink raw or datagram (0). The type's non-blocking and close-on-exec
/// flags do not count: a helper sets both.
pub fn helper_makes(family: i32, ty: i32, protocol: i32) -> bool {
    let ty = (ty as u32) & !crate::filter::blocks::SOCK_FLAGS;
    crate::filter::plain::HELPER_KINDS.iter().any(|k| {
        k.family == family as u32
            && k.ty == ty
            && k.protocols.is_none_or(|p| p.contains(&(protocol as u32)))
    })
}

/// The options of a tmpfs request as the broker sets them: each comma-separated part that is
/// not empty, a `key=value` with its value, a `key` alone as a flag.
pub fn tmpfs_options(options: &str) -> impl Iterator<Item = (&str, Option<&str>)> {
    options
        .split(',')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (p, None),
        })
}

/// What the sentry makes of an answer of its maker or a helper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Status 0, with a descriptor where one is due and none otherwise.
    Done,
    /// A positive status with no descriptor: that errno, and the channel stays.
    Refused(i32),
    /// Anything else (no answer, a wrong size, status 0 without its descriptor): the exchange
    /// broke.
    Broken,
}

/// The outcome of an answer: its bytes (none when the receive failed or timed out), whether a
/// descriptor came beside it, and whether one is due.
pub fn outcome(answer: Option<&[u8]>, has_fd: bool, fd_due: bool) -> Outcome {
    match answer.and_then(read_status) {
        Some(0) if has_fd == fd_due => Outcome::Done,
        Some(e) if e > 0 && !has_fd => Outcome::Refused(e),
        _ => Outcome::Broken,
    }
}

/// A status: 0 or a positive errno.
pub fn status(errno: i32) -> [u8; 4] {
    errno.to_le_bytes()
}

/// Reads a status answer.
pub fn read_status(msg: &[u8]) -> Option<i32> {
    let b: [u8; 4] = msg.try_into().ok()?;
    let s = i32::from_le_bytes(b);
    (s >= 0).then_some(s)
}

#[cfg(test)]
#[path = "maker.test.rs"]
mod tests;
