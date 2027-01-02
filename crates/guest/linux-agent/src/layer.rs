//! An image layer as an uncompressed tar: one entry after the other, each a header of 512 bytes
//! and its content, filled up to 512 bytes. What a header cannot hold stands in a PAX record
//! before it: a name of more than 100 bytes or not of ASCII, and a number past its octal digits.

use std::io::{Error, ErrorKind, Read, Result, Write};

const BLOCK: usize = 512;

/// What a header names a path's owner, mode and time by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Attributes {
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    /// Seconds since the Unix epoch.
    pub changed: u64,
}

/// What an entry is. A directory's path ends with a slash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind<'a> {
    File(u64),
    Link(&'a [u8]),
    Directory,
    Fifo,
}

/// The refusal of a layer larger than its reader takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TooLarge(pub u64);

impl std::fmt::Display for TooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the layer is larger than {} bytes", self.0)
    }
}

impl std::error::Error for TooLarge {}

/// Writes a layer of at most `most` bytes.
pub(crate) struct Layer<'a> {
    out: &'a mut dyn Write,
    written: u64,
    most: u64,
}

impl<'a> Layer<'a> {
    pub(crate) fn new(out: &'a mut dyn Write, most: u64) -> Layer<'a> {
        Layer {
            out,
            written: 0,
            most,
        }
    }

    /// Begins the entry of `path`. A file's content follows with [`Layer::content`].
    pub(crate) fn entry(&mut self, path: &[u8], kind: Kind<'_>, of: Attributes) -> Result<()> {
        let (flag, size, target) = match kind {
            Kind::File(size) => (b'0', size, &[][..]),
            Kind::Link(target) => (b'2', 0, target),
            Kind::Directory => (b'5', 0, &[][..]),
            Kind::Fifo => (b'6', 0, &[][..]),
        };
        // Known before its first byte is read.
        self.room_for(size)?;
        let mut records = Vec::new();
        if !fits(path) {
            record(&mut records, "path", path);
        }
        if !fits(target) {
            record(&mut records, "linkpath", target);
        }
        for (name, number, digits) in [
            ("size", size, 11),
            ("uid", u64::from(of.uid), 7),
            ("gid", u64::from(of.gid), 7),
        ] {
            if number >> (3 * digits) != 0 {
                record(&mut records, name, number.to_string().as_bytes());
            }
        }
        if !records.is_empty() {
            let around = Attributes {
                mode: 0o644,
                ..Attributes::default()
            };
            let size = records.len() as u64;
            self.put(&header(b"PaxHeaders/entry", b'x', size, &[], around))?;
            self.content(&mut records.as_slice(), size)?;
        }
        self.put(&header(path, flag, size, target, of))
    }

    /// The content of the file whose entry was begun with `size`: what `from` has of it, and zeros
    /// where a file became shorter since.
    pub(crate) fn content(&mut self, from: &mut dyn Read, size: u64) -> Result<()> {
        let mut buffer = vec![0u8; 64 << 10];
        let mut left = size;
        while left > 0 {
            let want = buffer
                .len()
                .min(usize::try_from(left).unwrap_or(usize::MAX));
            let Some(room) = buffer.get_mut(..want) else {
                break;
            };
            let read = match from.read(room) {
                Ok(0) => {
                    room.fill(0);
                    want
                }
                Ok(read) => read,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            self.put(room.get(..read).unwrap_or_default())?;
            left -= read as u64;
        }
        let past = usize::try_from(size % BLOCK as u64).unwrap_or(0);
        match past {
            0 => Ok(()),
            past => self.put([0u8; BLOCK].get(past..).unwrap_or_default()),
        }
    }

    /// Ends the layer; answers its bytes.
    pub(crate) fn end(mut self) -> Result<u64> {
        self.put(&[0u8; 2 * BLOCK])?;
        self.out.flush()?;
        Ok(self.written)
    }

    fn room_for(&self, more: u64) -> Result<()> {
        if self.written.saturating_add(more) > self.most {
            return Err(Error::new(ErrorKind::FileTooLarge, TooLarge(self.most)));
        }
        Ok(())
    }

    fn put(&mut self, bytes: &[u8]) -> Result<()> {
        self.room_for(bytes.len() as u64)?;
        self.out.write_all(bytes)?;
        self.written += bytes.len() as u64;
        Ok(())
    }
}

/// Whether a header's field of 100 bytes holds `name` as it is.
fn fits(name: &[u8]) -> bool {
    name.len() <= 100 && name.is_ascii()
}

/// Adds the PAX record of `name`: its own length in digits, which counts itself, a space, the name,
/// `=`, the value and a line's end.
fn record(records: &mut Vec<u8>, name: &str, value: &[u8]) {
    let around = name.len() + value.len() + 3;
    let mut length = around;
    while length != around + length.to_string().len() {
        length = around + length.to_string().len();
    }
    records.extend_from_slice(format!("{length} {name}=").as_bytes());
    records.extend_from_slice(value);
    records.push(b'\n');
}

/// A ustar header; what does not fit a field is cut, and a record before it has the whole.
fn header(path: &[u8], flag: u8, size: u64, target: &[u8], of: Attributes) -> [u8; BLOCK] {
    let mut block = [0u8; BLOCK];
    let mut field = |at: usize, bytes: &[u8], most: usize| {
        let bytes = bytes.get(..most).unwrap_or(bytes);
        if let Some(place) = block.get_mut(at..at + bytes.len()) {
            place.copy_from_slice(bytes);
        }
    };
    let octal = |number: u64, digits: usize| {
        let most = (1u64 << (3 * digits)) - 1;
        format!("{:0digits$o}", number & most)
    };
    field(0, path, 100);
    field(100, octal(u64::from(of.mode & 0o7777), 7).as_bytes(), 7);
    field(108, octal(u64::from(of.uid), 7).as_bytes(), 7);
    field(116, octal(u64::from(of.gid), 7).as_bytes(), 7);
    field(124, octal(size, 11).as_bytes(), 11);
    field(136, octal(of.changed, 11).as_bytes(), 11);
    // The sum counts its own field as spaces.
    field(148, b"        ", 8);
    field(156, &[flag], 1);
    field(157, target, 100);
    field(257, b"ustar\x0000", 8);
    let sum: u64 = block.iter().map(|byte| u64::from(*byte)).sum();
    if let Some(place) = block.get_mut(148..156) {
        place.copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    }
    block
}

#[cfg(test)]
#[path = "layer.test.rs"]
mod tests;
