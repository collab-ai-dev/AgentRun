//! The shared hash and the layouts that turn a digest into a 128-bit identity.
//!
//! `H(domain, f1..fn) = SHA-256(len(domain) || domain || len(f1) || f1 || ... )`, each `len` an
//! 8-byte big-endian byte count. Integer fields are big-endian at their stated width, a UUID
//! field is its 16 bytes and a text field its UTF-8 bytes.

use sha2::{Digest, Sha256};

use crate::uuid::Uuid;

/// A running computation of the shared hash, one length-prefixed field at a time.
#[derive(Clone, Debug)]
pub struct SharedHash {
    hasher: Sha256,
}

impl SharedHash {
    /// Starts the hash of `domain`, an ASCII string that is part of the identity it derives.
    pub fn new(domain: &str) -> Self {
        let mut hash = SharedHash {
            hasher: Sha256::new(),
        };
        hash.push(domain.as_bytes());
        hash
    }

    fn push(&mut self, bytes: &[u8]) {
        // A usize always fits a u64 on the platforms this workspace builds for.
        let len = bytes.len() as u64;
        self.hasher.update(len.to_be_bytes());
        self.hasher.update(bytes);
    }

    /// Adds a field of raw bytes.
    pub fn bytes(mut self, bytes: &[u8]) -> Self {
        self.push(bytes);
        self
    }

    /// Adds a text field: its UTF-8 bytes.
    pub fn text(self, text: &str) -> Self {
        self.bytes(text.as_bytes())
    }

    /// Adds a UUID field: its 16 bytes.
    pub fn uuid(self, uuid: Uuid) -> Self {
        self.bytes(uuid.as_bytes())
    }

    /// Adds a u64 field, 8 bytes big-endian.
    pub fn u64(self, value: u64) -> Self {
        self.bytes(&value.to_be_bytes())
    }

    /// Adds an i64 field, 8 bytes big-endian two's complement.
    pub fn i64(self, value: i64) -> Self {
        self.bytes(&value.to_be_bytes())
    }

    /// Adds a u32 field, 4 bytes big-endian.
    pub fn u32(self, value: u32) -> Self {
        self.bytes(&value.to_be_bytes())
    }

    /// Adds an optional field: a one-byte presence field (0 absent, 1 present), then, when
    /// present, the field's bytes. An absent field and an empty one stay apart.
    pub fn optional(self, bytes: Option<&[u8]>) -> Self {
        match bytes {
            Some(bytes) => self.bytes(&[1]).bytes(bytes),
            None => self.bytes(&[0]),
        }
    }

    /// The digest.
    pub fn finish(self) -> [u8; 32] {
        self.hasher.finalize().into()
    }
}

fn first16(d: &[u8; 32]) -> [u8; 16] {
    let mut b = [0u8; 16];
    b.copy_from_slice(&d[..16]);
    b
}

/// `v8(d)`: a UUIDv8 layout from a digest.
pub fn v8(d: &[u8; 32]) -> Uuid {
    let mut b = first16(d);
    b[6] = (d[6] & 0x0f) | 0x80;
    b[8] = (d[8] & 0x3f) | 0x80;
    Uuid::from_bytes(b)
}

/// `v7(t, d)`: a UUIDv7 layout with the time hint `t_ms` (48-bit Unix milliseconds).
pub fn v7(t_ms: u64, d: &[u8; 32]) -> Uuid {
    let mut b = first16(d);
    let t = t_ms.to_be_bytes();
    b[0..6].copy_from_slice(&t[2..8]);
    b[6] = (d[6] & 0x0f) | 0x70;
    b[8] = (d[8] & 0x3f) | 0x80;
    Uuid::from_bytes(b)
}

/// `keep(s, d)`: the layout of a source UUID `s`, so a derivation from a v7 source carries its
/// time hint and one from a v8 source carries none.
pub fn keep(s: Uuid, d: &[u8; 32]) -> Uuid {
    let s = s.as_bytes();
    let mut b = first16(d);
    b[0..6].copy_from_slice(&s[0..6]);
    b[6] = (s[6] & 0xf0) | (d[6] & 0x0f);
    b[8] = (s[8] & 0xc0) | (d[8] & 0x3f);
    Uuid::from_bytes(b)
}

/// The layout of an operation that follows another: `keep(source, d)` for a source with a time
/// hint, `v7(fallback_ms, d)` otherwise.
pub fn follow_on(source: Uuid, fallback_ms: u64, d: &[u8; 32]) -> Uuid {
    if source.time_hint_ms().is_some() {
        keep(source, d)
    } else {
        v7(fallback_ms, d)
    }
}

#[cfg(test)]
#[path = "hash.test.rs"]
mod tests;
