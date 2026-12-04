//! The primitives of a payload: integers little-endian; `i16` and `i32` two's complement; a
//! boolean is a byte, any nonzero value true; bytes are a `u32` length and the bytes; a string is
//! bytes decoded as UTF-8 with each invalid byte replaced; a byte list is a `u32` count and that
//! many byte strings; an option is a byte tag (nonzero present) and the value.
//!
//! A decoder reads within its payload only: a field past the end is a truncated frame, and a
//! count above the bytes left is refused before anything is allocated for it.

use snafu::ensure;

use crate::error::{CountTooLargeSnafu, Error, TruncatedSnafu};

/// Appends the primitives of a payload.
#[derive(Debug, Default)]
pub struct Encoder {
    out: Vec<u8>,
}

impl Encoder {
    /// An encoder that appends to `out`.
    pub fn new(out: Vec<u8>) -> Encoder {
        Encoder { out }
    }

    /// The bytes written so far.
    pub fn into_inner(self) -> Vec<u8> {
        self.out
    }

    pub fn u8(&mut self, v: u8) {
        self.out.push(v);
    }

    pub fn bool(&mut self, v: bool) {
        self.out.push(u8::from(v));
    }

    pub fn u16(&mut self, v: u16) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    pub fn i16(&mut self, v: i16) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    pub fn u32(&mut self, v: u32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    pub fn i32(&mut self, v: i32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    pub fn u64(&mut self, v: u64) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    /// A count of a list. A list longer than `u32::MAX` cannot be sent; its count saturates, and
    /// the frame bound refuses such a frame long before.
    pub fn count(&mut self, n: usize) {
        self.u32(u32::try_from(n).unwrap_or(u32::MAX));
    }

    pub fn bytes(&mut self, v: &[u8]) {
        self.count(v.len());
        self.out.extend_from_slice(v);
    }

    pub fn str(&mut self, v: &str) {
        self.bytes(v.as_bytes());
    }

    pub fn byte_list(&mut self, v: &[Vec<u8>]) {
        self.count(v.len());
        for b in v {
            self.bytes(b);
        }
    }

    /// An option's tag and, when present, its value.
    pub fn option<T>(&mut self, v: Option<&T>, f: impl FnOnce(&mut Encoder, &T)) {
        match v {
            Some(v) => {
                self.u8(1);
                f(self, v);
            }
            None => self.u8(0),
        }
    }
}

/// Reads the primitives of one payload.
#[derive(Debug)]
pub struct Decoder<'a> {
    rest: &'a [u8],
}

impl<'a> Decoder<'a> {
    pub fn new(payload: &'a [u8]) -> Decoder<'a> {
        Decoder { rest: payload }
    }

    /// The bytes not read yet. A decoder ignores payload bytes after the fields it reads.
    pub fn left(&self) -> usize {
        self.rest.len()
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        ensure!(self.rest.len() >= n, TruncatedSnafu);
        let (head, rest) = self.rest.split_at(n);
        self.rest = rest;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let mut a = [0; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }

    pub fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.array::<1>()?[0])
    }

    pub fn bool(&mut self) -> Result<bool, Error> {
        Ok(self.u8()? != 0)
    }

    pub fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn i16(&mut self) -> Result<i16, Error> {
        Ok(i16::from_le_bytes(self.array()?))
    }

    pub fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn i32(&mut self) -> Result<i32, Error> {
        Ok(i32::from_le_bytes(self.array()?))
    }

    pub fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    /// A count of a list, refused when above the bytes left: every entry takes at least a byte.
    pub fn count(&mut self) -> Result<usize, Error> {
        let count = self.u32()?;
        let left = self.left();
        let n = usize::try_from(count).unwrap_or(usize::MAX);
        ensure!(n <= left, CountTooLargeSnafu { count, left });
        Ok(n)
    }

    pub fn bytes(&mut self) -> Result<Vec<u8>, Error> {
        let n = self.u32()?;
        let n = usize::try_from(n).unwrap_or(usize::MAX);
        Ok(self.take(n)?.to_vec())
    }

    /// A string: bytes decoded as UTF-8, each invalid byte replaced.
    pub fn string(&mut self) -> Result<String, Error> {
        let n = self.u32()?;
        let n = usize::try_from(n).unwrap_or(usize::MAX);
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }

    /// A byte list, preallocating at most `cap` entries.
    pub fn byte_list(&mut self, cap: usize) -> Result<Vec<Vec<u8>>, Error> {
        let n = self.count()?;
        let mut v = Vec::with_capacity(n.min(cap));
        for _ in 0..n {
            v.push(self.bytes()?);
        }
        Ok(v)
    }

    /// A list of `n` entries read by `f`, preallocating at most `cap`.
    pub fn list<T>(
        &mut self,
        cap: usize,
        mut f: impl FnMut(&mut Decoder<'a>) -> Result<T, Error>,
    ) -> Result<Vec<T>, Error> {
        let n = self.count()?;
        let mut v = Vec::with_capacity(n.min(cap));
        for _ in 0..n {
            v.push(f(self)?);
        }
        Ok(v)
    }

    /// An option: a tag byte, nonzero present, then the value.
    pub fn option<T>(
        &mut self,
        f: impl FnOnce(&mut Decoder<'a>) -> Result<T, Error>,
    ) -> Result<Option<T>, Error> {
        if self.u8()? != 0 {
            f(self).map(Some)
        } else {
            Ok(None)
        }
    }
}

/// Entries of a list a decoder preallocates at most.
pub const LIST_PREALLOC: usize = 1024;
/// Labels of a metric sample a decoder preallocates at most.
pub const LABEL_PREALLOC: usize = 16;
/// Thread infos a decoder preallocates at most.
pub const THREAD_PREALLOC: usize = 4096;

#[cfg(test)]
#[path = "wire.test.rs"]
mod tests;
