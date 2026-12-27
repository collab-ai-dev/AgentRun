//! The extended records of a tar stream, read by the length that each one states.
//!
//! A PAX record is `<length> <key>=<value>` and a newline, and its value holds any byte: an ACL, a
//! capability or a path may hold a newline of its own. The tar reader takes each line for a
//! record. It refuses an entry with such a value, or finds in the value a record that nobody
//! wrote. [`PaxReader`] stands before it: it takes the extended attributes out of the stream and
//! hands them to the reader of the entry by [`Attributes`], leaves the records the tar reader
//! needs, and passes everything else through as it is.

use std::cell::RefCell;
use std::io::{self, Read};
use std::rc::Rc;

use tar::{EntryType, Header};

/// A record: its key and its value.
pub(crate) type Record = (Vec<u8>, Vec<u8>);

/// The keys of an extended attribute, as GNU tar and Go write one and as libarchive does.
pub(crate) const ATTRIBUTES: [&[u8]; 2] = [b"SCHILY.xattr.", b"LIBARCHIVE.xattr."];

const BLOCK: usize = 512;
/// The most bytes of one entry's records.
const MAX_RECORDS: u64 = 16 << 20;
/// Where a GNU header, and an extension of its map of holes, says that another one follows.
const MORE_HOLES: usize = 482;
const YET_MORE_HOLES: usize = 504;

/// The records of extended attributes of the entry the tar reader answered last.
#[derive(Clone, Default)]
pub(crate) struct Attributes(Rc<RefCell<Vec<Record>>>);

impl Attributes {
    /// Takes them.
    pub(crate) fn take(&self) -> Vec<Record> {
        self.0.take()
    }
}

/// A tar stream on its way to the tar reader.
pub(crate) struct PaxReader<R> {
    inner: R,
    /// What goes out before anything else is read.
    out: Vec<u8>,
    at: usize,
    /// The bytes of an entry's data that go through.
    through: u64,
    /// The stream's last entry was met, or something no entry begins with: the rest goes through.
    is_over: bool,
    /// Zeros stood where an entry's header should: the mark of an archive's end.
    is_marked: bool,
    attributes: Attributes,
    /// What the records before the next entry say of it.
    next: Option<Next>,
}

#[derive(Default)]
struct Next {
    attributes: Vec<Record>,
    size: Option<u64>,
}

fn malformed() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "malformed pax extension")
}

fn padded(size: u64) -> io::Result<u64> {
    size.checked_next_multiple_of(BLOCK as u64)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "a tar entry past any size"))
}

/// The records of `data`, each as long as it says; zeros may follow the last.
fn records(mut data: &[u8]) -> io::Result<Vec<Record>> {
    let mut out = Vec::new();
    while data.first().is_some_and(|&byte| byte != 0) {
        let digits = data.iter().take_while(|byte| byte.is_ascii_digit()).count();
        let length = std::str::from_utf8(&data[..digits])
            .ok()
            .and_then(|digits| digits.parse::<usize>().ok())
            .filter(|&length| length > digits + 1 && length <= data.len())
            .ok_or_else(malformed)?;
        let (record, rest) = data.split_at(length);
        let (b' ', Some((b'\n', record))) = (record[digits], record[digits + 1..].split_last())
        else {
            return Err(malformed());
        };
        let equals = (record.iter().position(|&byte| byte == b'=')).ok_or_else(malformed)?;
        out.push((record[..equals].to_vec(), record[equals + 1..].to_vec()));
        data = rest;
    }
    if data.iter().any(|&byte| byte != 0) {
        return Err(malformed());
    }
    Ok(out)
}

/// Appends the record of `key` and `value` to `out`.
pub(crate) fn put_record(out: &mut Vec<u8>, key: &[u8], value: &[u8]) {
    let body = key.len() + value.len() + 3;
    let mut length = body + 1;
    while length != body + length.to_string().len() {
        length = body + length.to_string().len();
    }
    out.extend_from_slice(length.to_string().as_bytes());
    out.push(b' ');
    out.extend_from_slice(key);
    out.push(b'=');
    out.extend_from_slice(value);
    out.push(b'\n');
}

impl<R: Read> PaxReader<R> {
    /// Reads `inner`, and hands the attributes of each entry to `attributes`.
    pub(crate) fn new(inner: R, attributes: Attributes) -> Self {
        PaxReader {
            inner,
            out: Vec::new(),
            at: 0,
            through: 0,
            is_over: false,
            is_marked: false,
            attributes,
            next: None,
        }
    }

    /// Whether the archive's end was met, and not only the end of the bytes: a stream that was
    /// cut between two entries reads as a shorter archive.
    pub(crate) fn met_its_end(&self) -> bool {
        self.is_marked
    }

    pub(crate) fn into_inner(self) -> R {
        self.inner
    }

    /// Reads a block onto `out`; answers how much of it there is.
    fn block(&mut self) -> io::Result<usize> {
        let start = self.out.len();
        let read = (&mut self.inner)
            .take(BLOCK as u64)
            .read_to_end(&mut self.out)?;
        debug_assert_eq!(self.out.len(), start + read);
        Ok(read)
    }

    /// Reads what stands where a header should.
    fn header(&mut self) -> io::Result<()> {
        self.out.clear();
        self.at = 0;
        let read = self.block()?;
        if read < BLOCK || self.out.iter().all(|&byte| byte == 0) {
            self.is_over = true;
            self.is_marked = read == BLOCK;
            return Ok(());
        }
        let header = Header::from_byte_slice(&self.out).clone();
        let Ok(size) = header.entry_size() else {
            // The tar reader says what is wrong with it.
            self.is_over = true;
            return Ok(());
        };
        let kind = header.entry_type();
        let is_known = header.as_gnu().is_some() || header.as_ustar().is_some();
        if is_known && kind == EntryType::XHeader {
            return self.extended(&header, size);
        }
        self.through = padded(size)?;
        if is_known && matches!(kind, EntryType::GNULongName | EntryType::GNULongLink) {
            return Ok(());
        }
        if kind == EntryType::XGlobalHeader {
            // Answered as an entry of its own; what was said of the next one stays said.
            self.attributes.take();
            return Ok(());
        }
        let next = self.next.take().unwrap_or_default();
        self.through = padded(next.size.unwrap_or(size))?;
        self.attributes.0.replace(next.attributes);
        if kind == EntryType::GNUSparse && header.as_gnu().is_some() {
            let mut more = self.out[MORE_HOLES];
            while more != 0 && self.block()? == BLOCK {
                more = self.out[self.out.len() - BLOCK + YET_MORE_HOLES];
            }
        }
        Ok(())
    }

    /// Takes an entry's records out of the stream and puts back those the tar reader needs.
    fn extended(&mut self, header: &Header, size: u64) -> io::Result<()> {
        if size > MAX_RECORDS || self.next.is_some() {
            return Err(malformed());
        }
        let stored = padded(size)?;
        let mut data = Vec::new();
        (&mut self.inner).take(stored).read_to_end(&mut data)?;
        if data.len() as u64 != stored {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        data.truncate(size as usize);
        let mut next = Next::default();
        let (mut kept, mut long) = (Vec::new(), Vec::new());
        for (key, value) in records(&data)? {
            if ATTRIBUTES.iter().any(|prefix| key.starts_with(prefix)) {
                next.attributes.push((key, value));
                continue;
            }
            if key == b"size" && next.size.is_none() {
                next.size = std::str::from_utf8(&value)
                    .ok()
                    .and_then(|v| v.parse().ok());
            }
            match (value.contains(&b'\n'), key.as_slice()) {
                (false, _) => put_record(&mut kept, &key, &value),
                (true, b"path") => long.push((EntryType::GNULongName, value)),
                (true, b"linkpath") => long.push((EntryType::GNULongLink, value)),
                // A comment, or an account's name: nothing reads it.
                (true, _) => {}
            }
        }
        self.next = Some(next);
        self.out.clear();
        if !kept.is_empty() {
            self.put(header.clone(), &kept)?;
        }
        for (kind, name) in long {
            let mut header = Header::new_gnu();
            header.set_entry_type(kind);
            self.put(header, &name)?;
        }
        Ok(())
    }

    fn put(&mut self, mut header: Header, data: &[u8]) -> io::Result<()> {
        header.set_size(data.len() as u64);
        header.set_cksum();
        self.out.extend_from_slice(header.as_bytes());
        self.out.extend_from_slice(data);
        let end = padded(self.out.len() as u64)?;
        self.out.resize(end as usize, 0);
        Ok(())
    }
}

impl<R: Read> Read for PaxReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.at == self.out.len() && !buf.is_empty() {
            if self.through > 0 {
                let most = buf
                    .len()
                    .min(usize::try_from(self.through).unwrap_or(usize::MAX));
                let read = self.inner.read(&mut buf[..most])?;
                self.through -= read as u64;
                return Ok(read);
            }
            if self.is_over {
                return self.inner.read(buf);
            }
            self.header()?;
        }
        let read = buf.len().min(self.out.len() - self.at);
        buf[..read].copy_from_slice(&self.out[self.at..self.at + read]);
        self.at += read;
        Ok(read)
    }
}

#[cfg(test)]
#[path = "pax.test.rs"]
mod tests;
