//! ONC RPC as the export server speaks it: record marking, the call header with its `AUTH_SYS`
//! credential, and accepted or denied replies, each with its record marker in one buffer.
//!
//! Bounds: a call record of at most 8 KiB; a credential and verifier of at most 400 bytes; a
//! machine name of at most 255 bytes and at most 16 groups; a reply of at most 1 MiB + 4,096
//! bytes.

/// The largest call record.
pub const MAX_CALL_BYTES: usize = 8 * 1024;
/// The largest reply.
pub const MAX_REPLY_BYTES: usize = (1 << 20) + 4_096;
/// The largest credential or verifier body.
pub const MAX_AUTH_BYTES: usize = 400;
/// The longest machine name.
pub const MAX_MACHINE_NAME: usize = 255;
/// The most groups of a credential.
pub const MAX_GROUPS: usize = 16;

/// The room a connection keeps for a call while its guest asks nothing.
const SMALL_READ_BYTES: usize = 512;

const LAST_FRAGMENT: u32 = 0x8000_0000;
const AUTH_NONE: u32 = 0;
/// The `AUTH_SYS` flavor.
pub const AUTH_SYS: u32 = 1;

/// XDR decoding of a call's body.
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

    /// Variable-length opaque data of at most `max` bytes, padded to four.
    pub fn opaque(&mut self, max: usize) -> Option<&'a [u8]> {
        let length = self.u32()? as usize;
        if length > max {
            return None;
        }
        let padded = length.checked_add(3)? & !3;
        if self.bytes.len() < padded {
            return None;
        }
        let (data, rest) = self.bytes.split_at(padded);
        self.bytes = rest;
        Some(&data[..length])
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

/// XDR encoding of a reply.
#[derive(Debug, Default)]
pub struct XdrOut {
    bytes: Vec<u8>,
}

impl XdrOut {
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

    /// Opaque data, padded to four.
    pub fn opaque(&mut self, data: &[u8]) -> &mut Self {
        self.u32(data.len() as u32);
        self.bytes.extend_from_slice(data);
        let pad = (4 - data.len() % 4) % 4;
        self.bytes.extend(std::iter::repeat_n(0, pad));
        self
    }

    /// Opaque data of `length` bytes that `fill` writes in their place, padded to four.
    pub fn opaque_with<E>(
        &mut self,
        length: usize,
        fill: impl FnOnce(&mut [u8]) -> Result<(), E>,
    ) -> Result<(), E> {
        let padded = length.next_multiple_of(4);
        self.bytes.reserve(4 + padded);
        self.u32(length as u32);
        let at = self.bytes.len();
        self.bytes.resize(at + padded, 0);
        fill(&mut self.bytes[at..at + length])
    }

    /// Takes back all past the first `length` bytes.
    pub fn truncate(&mut self, length: usize) {
        self.bytes.truncate(length);
    }

    /// The encoded bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// A reply begun by [`accepted`] or by [`denied`], its record marker written.
    pub fn into_record(self) -> Vec<u8> {
        mark(self.bytes)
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
    record: Vec<u8>,
}

/// Why a stream of records is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordRefusal {
    /// A record past its bound.
    TooLarge,
}

impl RecordReader {
    /// Takes received bytes.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// Where a read of the socket puts what it received, behind what is held. A connection whose
    /// guest asks nothing keeps room for one small call.
    pub fn room(&mut self) -> &mut Vec<u8> {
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
    pub fn next_record(&mut self) -> Result<Option<Vec<u8>>, RecordRefusal> {
        let mut at = 0;
        let next = loop {
            let Some(header) = self.buffer[at..].first_chunk::<4>() else {
                break Ok(None);
            };
            let header = u32::from_be_bytes(*header);
            let length = (header & !LAST_FRAGMENT) as usize;
            if self.record.len() + length > MAX_CALL_BYTES {
                break Err(RecordRefusal::TooLarge);
            }
            let Some(fragment) = self.buffer.get(at + 4..at + 4 + length) else {
                break Ok(None);
            };
            self.record.extend_from_slice(fragment);
            at += 4 + length;
            if header & LAST_FRAGMENT != 0 {
                break Ok(Some(std::mem::take(&mut self.record)));
            }
        };
        // Once for all of them: a guest may send its bytes in fragments of nothing.
        self.buffer.drain(..at);
        next
    }
}

/// An `AUTH_SYS` credential.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthSys {
    pub machine: String,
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
    /// The credential where it is `AUTH_SYS`.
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
    let (program, version, procedure) = match (xdr.u32(), xdr.u32(), xdr.u32()) {
        (Some(a), Some(b), Some(c)) => (a, b, c),
        _ => return Err(CallRefusal::Garbage),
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
    let _verifier_flavor = xdr.u32().ok_or(CallRefusal::Garbage)?;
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
    let machine = xdr.string(MAX_MACHINE_NAME)?.to_owned();
    let uid = xdr.u32()?;
    let gid = xdr.u32()?;
    let count = xdr.u32()? as usize;
    if count > MAX_GROUPS {
        return None;
    }
    let groups = (0..count).map(|_| xdr.u32()).collect::<Option<Vec<_>>>()?;
    Some(AuthSys {
        machine,
        uid,
        gid,
        groups,
    })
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

/// The head of an accepted reply of `xid`: room for the record marker, and the RPC header up to
/// its status. The procedure writes its body behind it, in the one buffer of the reply.
pub fn accepted(xid: u32, accept: Accept) -> XdrOut {
    let mut out = XdrOut::default();
    out.u32(0)
        .u32(xid)
        .u32(1)
        .u32(0)
        .u32(AUTH_NONE)
        .u32(0)
        .u32(accept as u32);
    if accept == Accept::ProgramMismatch {
        out.u32(3).u32(3);
    }
    out
}

/// A denied reply of `xid`: an RPC version mismatch or a bad credential.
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
    Some(out.into_record())
}

fn mark(mut bytes: Vec<u8>) -> Vec<u8> {
    let length = (bytes.len() - 4) as u32;
    bytes[..4].copy_from_slice(&(length | LAST_FRAGMENT).to_be_bytes());
    bytes
}

#[cfg(test)]
#[path = "rpc.test.rs"]
pub(crate) mod tests;
