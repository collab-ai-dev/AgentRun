//! ONC RPC as a session's server speaks it over TCP: record marking, the call header with its
//! `AUTH_SYS` credential, accepted and denied replies.
//!
//! Bounds: a call record of at most 1 MiB + 64 KiB (a `WRITE` of 1 MiB and its header); a
//! credential or verifier of at most 400 bytes; at most 16 groups.

/// The largest call record.
pub const MAX_CALL_BYTES: usize = (1 << 20) + (64 << 10);
/// The largest credential or verifier body.
pub const MAX_AUTH_BYTES: usize = 400;
/// The longest machine name of a credential.
pub const MAX_MACHINE_NAME: usize = 255;
/// The most groups of a credential.
pub const MAX_GROUPS: usize = 16;

const LAST_FRAGMENT: u32 = 0x8000_0000;
/// The marker and the header before the body of an accepted reply.
pub const REPLY_HEAD_BYTES: usize = 28;
/// The room a connection keeps while its client asks nothing: a small call fits in it.
const SMALL_READ_BYTES: usize = 512;
/// The `AUTH_NONE` flavor.
pub const AUTH_NONE: u32 = 0;
/// The `AUTH_SYS` flavor.
pub const AUTH_SYS: u32 = 1;

/// XDR decoding.
#[derive(Debug)]
pub struct Xdr<'a> {
    bytes: &'a [u8],
}

impl<'a> Xdr<'a> {
    /// A decoder of `bytes`.
    pub fn new(bytes: &'a [u8]) -> Self {
        Xdr { bytes }
    }

    /// A u32.
    pub fn u32(&mut self) -> Option<u32> {
        let (head, rest) = self.bytes.split_first_chunk::<4>()?;
        self.bytes = rest;
        Some(u32::from_be_bytes(*head))
    }

    /// A u64.
    pub fn u64(&mut self) -> Option<u64> {
        let (head, rest) = self.bytes.split_first_chunk::<8>()?;
        self.bytes = rest;
        Some(u64::from_be_bytes(*head))
    }

    /// A boolean.
    pub fn bool(&mut self) -> Option<bool> {
        match self.u32()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    /// Fixed-length opaque data of `n` bytes, padded to four.
    pub fn fixed(&mut self, n: usize) -> Option<&'a [u8]> {
        let padded = n.checked_add(3)? & !3;
        if self.bytes.len() < padded {
            return None;
        }
        let (data, rest) = self.bytes.split_at(padded);
        self.bytes = rest;
        Some(&data[..n])
    }

    /// Variable-length opaque data of at most `max` bytes, padded to four.
    pub fn opaque(&mut self, max: usize) -> Option<&'a [u8]> {
        let length = self.u32()? as usize;
        if length > max {
            return None;
        }
        self.fixed(length)
    }

    /// A string of at most `max` bytes.
    pub fn string(&mut self, max: usize) -> Option<&'a str> {
        std::str::from_utf8(self.opaque(max)?).ok()
    }

    /// What is left.
    pub fn rest(&self) -> &'a [u8] {
        self.bytes
    }
}

/// XDR encoding.
#[derive(Debug, Default)]
pub struct XdrOut {
    bytes: Vec<u8>,
}

impl XdrOut {
    /// An encoder with room for `capacity` bytes.
    pub fn with_capacity(capacity: usize) -> Self {
        XdrOut {
            bytes: Vec::with_capacity(capacity),
        }
    }

    /// An encoder of an accepted reply's body, behind the place of its header: [`answered`]
    /// writes that one, and the body is sent from where it was encoded.
    pub fn answer() -> Self {
        let mut bytes = Vec::with_capacity(256);
        bytes.resize(REPLY_HEAD_BYTES, 0);
        XdrOut { bytes }
    }

    /// A u32.
    pub fn u32(&mut self, value: u32) -> &mut Self {
        self.bytes.extend_from_slice(&value.to_be_bytes());
        self
    }

    /// A u64.
    pub fn u64(&mut self, value: u64) -> &mut Self {
        self.bytes.extend_from_slice(&value.to_be_bytes());
        self
    }

    /// A boolean.
    pub fn bool(&mut self, value: bool) -> &mut Self {
        self.u32(u32::from(value))
    }

    /// Fixed-length opaque data, padded to four.
    pub fn fixed(&mut self, data: &[u8]) -> &mut Self {
        self.bytes.extend_from_slice(data);
        let pad = (4 - data.len() % 4) % 4;
        self.bytes.extend(std::iter::repeat_n(0, pad));
        self
    }

    /// Variable-length opaque data, padded to four.
    pub fn opaque(&mut self, data: &[u8]) -> &mut Self {
        self.u32(u32::try_from(data.len()).unwrap_or(u32::MAX));
        self.fixed(data)
    }

    /// Opaque data of `length` bytes that `fill` writes in their place, padded to four.
    pub fn opaque_with<E>(
        &mut self,
        length: u32,
        fill: impl FnOnce(&mut [u8]) -> Result<(), E>,
    ) -> Result<(), E> {
        let data = length as usize;
        let padded = data.next_multiple_of(4);
        self.bytes.reserve(4 + padded);
        self.u32(length);
        let at = self.bytes.len();
        self.bytes.resize(at + padded, 0);
        fill(&mut self.bytes[at..at + data])
    }

    /// The encoded bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// The bytes so far.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Whether nothing is encoded.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// Reassembles call records from record-marked fragments.
#[derive(Debug, Default)]
pub struct RecordReader {
    buffer: Vec<u8>,
    start: usize,
    record: Vec<u8>,
}

/// A stream of records past its bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge;

impl RecordReader {
    /// Takes received bytes.
    pub fn push(&mut self, bytes: &[u8]) {
        if self.start > 0 && self.start == self.buffer.len() {
            self.buffer.clear();
            self.start = 0;
        }
        self.buffer.extend_from_slice(bytes);
    }

    /// Where a read of the socket puts what it received, behind what is held.
    pub fn room(&mut self) -> &mut Vec<u8> {
        self.compact();
        if self.buffer.is_empty() {
            if self.buffer.capacity() > SMALL_READ_BYTES {
                self.buffer = Vec::new();
            }
            self.buffer.reserve_exact(SMALL_READ_BYTES);
        } else {
            self.buffer.reserve(MAX_CALL_BYTES);
        }
        &mut self.buffer
    }

    /// The next whole record, if the bytes hold one.
    pub fn next_record(&mut self) -> Result<Option<Vec<u8>>, TooLarge> {
        loop {
            let pending = &self.buffer[self.start..];
            let Some(header) = pending.first_chunk::<4>() else {
                self.compact();
                return Ok(None);
            };
            let header = u32::from_be_bytes(*header);
            let length = (header & !LAST_FRAGMENT) as usize;
            if self.record.len().saturating_add(length) > MAX_CALL_BYTES {
                return Err(TooLarge);
            }
            if pending.len() < 4 + length {
                self.compact();
                return Ok(None);
            }
            self.record.extend_from_slice(&pending[4..4 + length]);
            self.start += 4 + length;
            if header & LAST_FRAGMENT != 0 {
                return Ok(Some(std::mem::take(&mut self.record)));
            }
        }
    }

    fn compact(&mut self) {
        if self.start > 0 {
            self.buffer.drain(..self.start);
            self.start = 0;
        }
    }
}

/// An `AUTH_SYS` credential.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthSys {
    pub uid: u32,
    pub gid: u32,
    pub groups: Vec<u32>,
}

/// A call's header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call<'a> {
    pub xid: u32,
    pub program: u32,
    pub version: u32,
    pub procedure: u32,
    /// The credential where it is `AUTH_SYS`; any other flavor calls as nobody.
    pub auth: Option<AuthSys>,
    /// The procedure's arguments.
    pub arguments: &'a [u8],
}

/// Why a call is refused before its procedure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallRefusal {
    /// Not a call, or malformed: no reply can name it.
    Garbage,
    /// RPC version other than 2, with the call's xid.
    RpcMismatch(u32),
    /// A credential past its bounds, with the call's xid.
    BadCredential(u32),
}

/// Decodes a call's header.
pub fn parse_call(record: &[u8]) -> Result<Call<'_>, CallRefusal> {
    let mut xdr = Xdr::new(record);
    let xid = xdr.u32().ok_or(CallRefusal::Garbage)?;
    if xdr.u32() != Some(0) {
        return Err(CallRefusal::Garbage);
    }
    if xdr.u32() != Some(2) {
        return Err(CallRefusal::RpcMismatch(xid));
    }
    let (Some(program), Some(version), Some(procedure)) = (xdr.u32(), xdr.u32(), xdr.u32()) else {
        return Err(CallRefusal::Garbage);
    };
    let flavor = xdr.u32().ok_or(CallRefusal::Garbage)?;
    let body = xdr
        .opaque(MAX_AUTH_BYTES)
        .ok_or(CallRefusal::BadCredential(xid))?;
    let auth = if flavor == AUTH_SYS {
        Some(auth_sys(body).ok_or(CallRefusal::BadCredential(xid))?)
    } else {
        None
    };
    let _verifier = xdr.u32().ok_or(CallRefusal::Garbage)?;
    xdr.opaque(MAX_AUTH_BYTES)
        .ok_or(CallRefusal::BadCredential(xid))?;
    Ok(Call {
        xid,
        program,
        version,
        procedure,
        auth,
        arguments: xdr.rest(),
    })
}

fn auth_sys(body: &[u8]) -> Option<AuthSys> {
    let mut xdr = Xdr::new(body);
    let _stamp = xdr.u32()?;
    let _machine = xdr.string(MAX_MACHINE_NAME)?;
    let uid = xdr.u32()?;
    let gid = xdr.u32()?;
    let count = xdr.u32()? as usize;
    if count > MAX_GROUPS {
        return None;
    }
    let groups = (0..count).map(|_| xdr.u32()).collect::<Option<Vec<_>>>()?;
    Some(AuthSys { uid, gid, groups })
}

/// How an accepted call went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accept {
    Success = 0,
    ProgramUnavailable = 1,
    ProgramMismatch = 2,
    ProcedureUnavailable = 3,
    GarbageArguments = 4,
}

/// The accepted reply of `xid` whose body `out` holds, which [`XdrOut::answer`] made.
pub fn answered(xid: u32, accept: Accept, out: XdrOut) -> Vec<u8> {
    let mut bytes = out.into_bytes();
    let header = [xid, 1, 0, AUTH_NONE, 0, accept as u32];
    for (word, at) in header.iter().zip(bytes[4..REPLY_HEAD_BYTES].chunks_mut(4)) {
        at.copy_from_slice(&word.to_be_bytes());
    }
    mark(bytes)
}

/// The accepted reply of a call `xid` that no procedure answered.
pub fn unanswered(xid: u32, accept: Accept) -> Vec<u8> {
    let mut out = XdrOut::answer();
    if accept == Accept::ProgramMismatch {
        out.u32(3).u32(3);
    }
    answered(xid, accept, out)
}

/// A denied reply: an RPC version mismatch or a bad credential.
pub fn denied(refusal: CallRefusal) -> Option<Vec<u8>> {
    let mut out = XdrOut::default();
    out.u32(0);
    match refusal {
        CallRefusal::Garbage => return None,
        CallRefusal::RpcMismatch(xid) => {
            out.u32(xid).u32(1).u32(1).u32(0).u32(2).u32(2);
        }
        CallRefusal::BadCredential(xid) => {
            // AUTH_ERROR, AUTH_BADCRED.
            out.u32(xid).u32(1).u32(1).u32(1).u32(1);
        }
    }
    Some(mark(out.into_bytes()))
}

fn mark(mut bytes: Vec<u8>) -> Vec<u8> {
    let length = u32::try_from(bytes.len() - 4).unwrap_or(u32::MAX >> 1);
    bytes[..4].copy_from_slice(&(length | LAST_FRAGMENT).to_be_bytes());
    bytes
}

/// A call record of `program`, `version` and `procedure` with an `AUTH_SYS` credential of
/// `uid`/`gid` and `arguments`, record-marked: the node's probe, and the tests' client.
pub fn call(
    xid: u32,
    program: u32,
    version: u32,
    procedure: u32,
    uid: u32,
    gid: u32,
    arguments: &[u8],
) -> Vec<u8> {
    let mut credential = XdrOut::default();
    credential.u32(0).opaque(b"node").u32(uid).u32(gid).u32(0);
    let credential = credential.into_bytes();
    let mut out = XdrOut::with_capacity(64 + arguments.len());
    out.u32(0)
        .u32(xid)
        .u32(0)
        .u32(2)
        .u32(program)
        .u32(version)
        .u32(procedure)
        .u32(AUTH_SYS)
        .opaque(&credential)
        .u32(AUTH_NONE)
        .u32(0);
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(arguments);
    mark(bytes)
}

/// The body of an accepted, successful reply record (without its marker): `None` where the
/// reply is denied or not a success.
pub fn reply_body(record: &[u8]) -> Option<(u32, &[u8])> {
    let mut xdr = Xdr::new(record);
    let xid = xdr.u32()?;
    if xdr.u32()? != 1 || xdr.u32()? != 0 {
        return None;
    }
    let _flavor = xdr.u32()?;
    xdr.opaque(MAX_AUTH_BYTES)?;
    if xdr.u32()? != Accept::Success as u32 {
        return None;
    }
    Some((xid, xdr.rest()))
}

#[cfg(test)]
#[path = "rpc.test.rs"]
mod tests;
