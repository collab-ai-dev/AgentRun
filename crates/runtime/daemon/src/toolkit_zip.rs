//! A toolkit source's zip archive as one tar stream, read from memory through its central
//! directory: each entry stored or deflated, its CRC checked, a Unix archiver's mode, directory
//! and symbolic link kept, any other host's entries made files of mode 0644 and directories of
//! mode 0755. Zip64, encryption, any other method, an absolute or `..` name and an output past
//! its bound are refused; the confined child filters what the stream names after this.

use std::io::Read as _;

/// The most entries an archive holds.
pub const MAX_ENTRIES: usize = 65_535;

const END_SIGNATURE: u32 = 0x0605_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const END_BYTES: usize = 22;
const CENTRAL_BYTES: usize = 46;
const LOCAL_BYTES: usize = 30;
/// The host byte of a Unix archiver.
const UNIX_HOST: u16 = 3;
const KIND_MASK: u32 = 0o170_000;
const KIND_DIRECTORY: u32 = 0o040_000;
const KIND_LINK: u32 = 0o120_000;
const KIND_FILE: u32 = 0o100_000;

fn u16_at(bytes: &[u8], at: usize) -> Result<u16, String> {
    bytes
        .get(at..at + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| "the zip archive ends inside a header".to_owned())
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32, String> {
    bytes
        .get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| "the zip archive ends inside a header".to_owned())
}

fn usize_of(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// One entry as the central directory names it.
struct Entry {
    name: String,
    method: u16,
    crc: u32,
    compressed: usize,
    size: usize,
    local: usize,
    host: u16,
    external: u32,
    flags: u16,
}

/// Where the end record is: the last signature within the end's reach.
fn end_record(bytes: &[u8]) -> Result<usize, String> {
    let last = bytes
        .len()
        .checked_sub(END_BYTES)
        .ok_or_else(|| "the source is no zip archive".to_owned())?;
    let first = last.saturating_sub(usize::from(u16::MAX));
    (first..=last)
        .rev()
        .find(|at| u32_at(bytes, *at).is_ok_and(|sig| sig == END_SIGNATURE))
        .ok_or_else(|| "the source is no zip archive: no end record".to_owned())
}

/// The longest name of an entry, and the most of a name that an error shows.
const NAME_BYTES: usize = 4_095;
const SHOWN_BYTES: usize = 256;

/// The start of an entry's name, as an error shows it.
fn shown(name: &str) -> &str {
    agentrun_error::bounded(name, SHOWN_BYTES)
}

fn entries(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    let end = end_record(bytes)?;
    let count = u16_at(bytes, end + 10)?;
    let offset = u32_at(bytes, end + 16)?;
    if count == u16::MAX || offset == u32::MAX {
        return Err("a zip64 archive is not read".to_owned());
    }
    let mut at = usize_of(offset);
    let mut out = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        if u32_at(bytes, at)? != CENTRAL_SIGNATURE {
            return Err("the zip archive's central directory is torn".to_owned());
        }
        let name_len = usize::from(u16_at(bytes, at + 28)?);
        let extra_len = usize::from(u16_at(bytes, at + 30)?);
        let comment_len = usize::from(u16_at(bytes, at + 32)?);
        let name = bytes
            .get(at + CENTRAL_BYTES..at + CENTRAL_BYTES + name_len)
            .ok_or_else(|| "a zip entry's name runs past the archive".to_owned())?;
        let name = std::str::from_utf8(name)
            .map_err(|_| "a zip entry's name is not UTF-8".to_owned())?
            .to_owned();
        if name.len() > NAME_BYTES {
            return Err(format!("zip entry {}: a name too long", shown(&name)));
        }
        let compressed = u32_at(bytes, at + 20)?;
        let size = u32_at(bytes, at + 24)?;
        let local = u32_at(bytes, at + 42)?;
        if compressed == u32::MAX || size == u32::MAX || local == u32::MAX {
            return Err("a zip64 entry is not read".to_owned());
        }
        out.push(Entry {
            name,
            method: u16_at(bytes, at + 10)?,
            crc: u32_at(bytes, at + 16)?,
            compressed: usize_of(compressed),
            size: usize_of(size),
            local: usize_of(local),
            host: u16_at(bytes, at + 4)? >> 8,
            external: u32_at(bytes, at + 38)?,
            flags: u16_at(bytes, at + 8)?,
        });
        at += CENTRAL_BYTES + name_len + extra_len + comment_len;
    }
    Ok(out)
}

/// The bytes an entry holds, inflated and checked against its CRC.
fn data(bytes: &[u8], entry: &Entry, left: usize) -> Result<Vec<u8>, String> {
    if entry.flags & 1 != 0 {
        return Err(format!("zip entry {} is encrypted", shown(&entry.name)));
    }
    if entry.size > left {
        return Err("the zip archive unpacks past its bound".to_owned());
    }
    let at = entry.local;
    if u32_at(bytes, at)? != LOCAL_SIGNATURE {
        return Err(format!(
            "zip entry {}'s local header is torn",
            shown(&entry.name)
        ));
    }
    let start = at
        + LOCAL_BYTES
        + usize::from(u16_at(bytes, at + 26)?)
        + usize::from(u16_at(bytes, at + 28)?);
    let stored = bytes
        .get(start..start.saturating_add(entry.compressed))
        .ok_or_else(|| format!("zip entry {} runs past the archive", shown(&entry.name)))?;
    let out = match entry.method {
        0 => stored.to_vec(),
        8 => {
            let mut out = Vec::with_capacity(entry.size);
            flate2::read::DeflateDecoder::new(stored)
                .take(entry.size as u64 + 1)
                .read_to_end(&mut out)
                .map_err(|error| {
                    format!("zip entry {} does not inflate: {error}", shown(&entry.name))
                })?;
            out
        }
        other => {
            return Err(format!(
                "zip entry {} is stored by method {other}, which is not read",
                shown(&entry.name)
            ));
        }
    };
    if out.len() != entry.size {
        return Err(format!(
            "zip entry {} is not its stated size",
            shown(&entry.name)
        ));
    }
    let mut crc = flate2::Crc::new();
    crc.update(&out);
    if crc.sum() != entry.crc {
        return Err(format!("zip entry {} fails its CRC", shown(&entry.name)));
    }
    Ok(out)
}

/// The archive `bytes` as one tar stream, unpacking at most `bound` bytes of file data.
pub fn tar_of_zip(bytes: &[u8], bound: u64) -> Result<Vec<u8>, String> {
    let entries = entries(bytes)?;
    if entries.len() > MAX_ENTRIES {
        return Err("the zip archive holds too many entries".to_owned());
    }
    let mut left = usize::try_from(bound).unwrap_or(usize::MAX);
    let mut builder = tar::Builder::new(Vec::new());
    for entry in &entries {
        let name = entry.name.trim_end_matches('/');
        if name.is_empty()
            || entry.name.starts_with('/')
            || name.split('/').any(|part| part == ".." || part.is_empty())
        {
            return Err(format!(
                "zip entry {:?} names no path in the image",
                shown(&entry.name)
            ));
        }
        let unix = (entry.host == UNIX_HOST).then_some(entry.external >> 16);
        let directory = entry.name.ends_with('/')
            || unix.is_some_and(|mode| mode & KIND_MASK == KIND_DIRECTORY);
        let link = unix.is_some_and(|mode| mode & KIND_MASK == KIND_LINK);
        let mode = match unix {
            Some(mode) if mode & KIND_MASK != 0 => mode & 0o7777,
            _ if directory => 0o755,
            _ => 0o644,
        };
        let mut header = tar::Header::new_gnu();
        header.set_mode(mode);
        if directory {
            header.set_entry_type(tar::EntryType::Directory);
            header.set_size(0);
            header.set_cksum();
            builder
                .append_data(&mut header, name, std::io::empty())
                .map_err(|error| format!("the stream's entry {name}: {error}"))?;
            continue;
        }
        let content = data(bytes, entry, left)?;
        left -= content.len();
        if link {
            let target = std::str::from_utf8(&content)
                .map_err(|_| format!("zip link {name}'s target is not UTF-8"))?;
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_size(0);
            builder
                .append_link(&mut header, name, target)
                .map_err(|error| format!("the stream's link {name}: {error}"))?;
            continue;
        }
        if unix.is_some_and(|mode| mode & KIND_MASK != KIND_FILE && mode & KIND_MASK != 0) {
            return Err(format!(
                "zip entry {name} is neither a file, a directory nor a link"
            ));
        }
        header.set_entry_type(tar::EntryType::Regular);
        header.set_size(content.len() as u64);
        header.set_cksum();
        builder
            .append_data(&mut header, name, content.as_slice())
            .map_err(|error| format!("the stream's entry {name}: {error}"))?;
    }
    builder
        .into_inner()
        .map_err(|error| format!("the stream: {error}"))
}

#[cfg(test)]
#[path = "toolkit_zip.test.rs"]
mod tests;
