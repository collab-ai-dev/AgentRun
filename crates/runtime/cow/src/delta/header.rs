//! The 4096-byte header of a local delta.

use snafu::ensure;

use super::{DeltaLayout, HEADER, MAGIC, MAX_ALLOCATE_AHEAD, MAX_PARENT_NAME};
use crate::codec::{
    array, check_file_name, check_magic, check_size, check_zero, crc_without, exact, file_name,
    put, u16_at, u32_at, u64_at,
};
use crate::error::{ChecksumSnafu, Format, NameSnafu, Result, ValueSnafu};

const HEADER_LEN: usize = HEADER as usize;
const CRC_AT: usize = 28;
const NAME_AT: usize = 32;
const REMOTE_AT: usize = 4056;
const FORMAT: Format = Format::DeltaHeader;

/// What a delta's parent is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParentKind {
    /// A raw file: the base.
    RawFile,
    /// A sealed delta.
    SealedDelta,
    /// A read-only device descriptor: a served immutable base.
    DeviceDescriptor,
}

/// What a flush of the writer does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlushPolicy {
    /// A flush orders requests and writes nothing.
    Order,
    /// A flush also syncs the file.
    Sync,
}

/// How the writer reaches its own payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PayloadCache {
    /// Direct I/O.
    Direct,
    /// The page cache.
    PageCache,
}

/// Whether the file holds its payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKind {
    /// A file that holds its payload.
    Payload,
    /// A remote part's descriptor: a complete map and no payload.
    RemoteDescriptor,
}

/// The remote part a file names: the part's digest and its generations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RemotePart {
    /// The digest of the published chain the part belongs to. Never all zero.
    pub digest: [u8; 32],
    /// The first generation of the part.
    pub first: u32,
    /// The last generation of the part, at least `first`.
    pub last: u32,
}

/// The header of a local delta.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeltaHeader {
    /// The logical size: 1 to `MAX_SIZE`, a multiple of 4096.
    pub size: u64,
    /// Whether the file is sealed (immutable) rather than a writer.
    pub sealed: bool,
    /// What the parent is.
    pub parent_kind: ParentKind,
    /// The parent's file name, which resolves in the directory of the writer.
    pub parent_name: String,
    /// What a flush of the writer does.
    pub flush_policy: FlushPolicy,
    /// How the writer reaches its own payload.
    pub payload_cache: PayloadCache,
    /// 0 for a writer sealed as it is; for a fold, one more than the highest level it folds.
    pub level: u8,
    /// Whether the file holds its payload or is a remote part's descriptor.
    pub part_kind: PartKind,
    /// 0 for none; k in 1..=8: a writer allocates 2^k blocks at its first write into a chunk.
    pub allocate_ahead: u8,
    /// Whether the writer was created to rebase.
    pub rebase: bool,
    /// The remote part the file names: a descriptor's, or a filled part's (sealed, holding the
    /// part's payload). `None` for every other file.
    pub remote: Option<RemotePart>,
}

impl DeltaHeader {
    /// Decodes and validates a header of exactly 4096 bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let b: &[u8; HEADER_LEN] = exact(FORMAT, "header_size", bytes)?;
        check_magic(FORMAT, array(b, 0), &MAGIC, 3)?;
        let stored = u32_at(b, CRC_AT);
        let computed = crc_without(b, CRC_AT);
        ensure!(
            stored == computed,
            ChecksumSnafu {
                format: FORMAT,
                field: "header_crc",
                stored,
                computed,
            }
        );
        let size = u64_at(b, 8);
        check_size(FORMAT, size)?;
        let sealed = flag(b[16], "sealed")?;
        let parent_kind = match b[17] {
            0 => ParentKind::RawFile,
            1 => ParentKind::SealedDelta,
            2 => ParentKind::DeviceDescriptor,
            other => return bad_flag("parent_kind", other),
        };
        let flush_policy = if flag(b[20], "flush_policy")? {
            FlushPolicy::Sync
        } else {
            FlushPolicy::Order
        };
        let payload_cache = if flag(b[21], "payload_cache")? {
            PayloadCache::PageCache
        } else {
            PayloadCache::Direct
        };
        let level = b[22];
        let part_kind = if flag(b[23], "part_kind")? {
            PartKind::RemoteDescriptor
        } else {
            PartKind::Payload
        };
        let allocate_ahead = b[24];
        if allocate_ahead > MAX_ALLOCATE_AHEAD {
            return bad_flag("allocate_ahead", allocate_ahead);
        }
        let rebase = flag(b[25], "rebase")?;
        let name_len = usize::from(u16_at(b, 18));
        ensure!(
            (1..=MAX_PARENT_NAME).contains(&name_len),
            NameSnafu {
                format: FORMAT,
                field: "parent_name",
                reason: if name_len == 0 {
                    "it is empty"
                } else {
                    "it does not end before byte 4056"
                },
            }
        );
        let parent_name = file_name(
            FORMAT,
            "parent_name",
            &b[NAME_AT..NAME_AT + name_len],
            MAX_PARENT_NAME,
        )?
        .to_owned();
        check_zero(FORMAT, "reserved", &b[26..CRC_AT], 26)?;
        check_zero(
            FORMAT,
            "reserved",
            &b[NAME_AT + name_len..REMOTE_AT],
            (NAME_AT + name_len) as u64,
        )?;
        let digest: [u8; 32] = array(b, REMOTE_AT);
        let first = u32_at(b, REMOTE_AT + 32);
        let last = u32_at(b, REMOTE_AT + 36);
        let remote = if digest == [0; 32] {
            ensure!(
                first == 0,
                ValueSnafu {
                    format: FORMAT,
                    field: "remote_first",
                    value: u64::from(first),
                    reason: "a file that names no part has a zero first generation",
                }
            );
            ensure!(
                last == 0,
                ValueSnafu {
                    format: FORMAT,
                    field: "remote_last",
                    value: u64::from(last),
                    reason: "a file that names no part has a zero last generation",
                }
            );
            None
        } else {
            Some(RemotePart {
                digest,
                first,
                last,
            })
        };
        let header = DeltaHeader {
            size,
            sealed,
            parent_kind,
            parent_name,
            flush_policy,
            payload_cache,
            level,
            part_kind,
            allocate_ahead,
            rebase,
            remote,
        };
        header.check_part()?;
        Ok(header)
    }

    /// Checks every rule a header keeps, as [`DeltaHeader::decode`] does.
    pub fn validate(&self) -> Result<()> {
        check_size(FORMAT, self.size)?;
        check_file_name(FORMAT, "parent_name", &self.parent_name, MAX_PARENT_NAME)?;
        if self.allocate_ahead > MAX_ALLOCATE_AHEAD {
            return bad_flag("allocate_ahead", self.allocate_ahead);
        }
        self.check_part()
    }

    /// Writes the header into `out`, after [`DeltaHeader::validate`].
    pub fn encode_into(&self, out: &mut [u8; HEADER_LEN]) -> Result<()> {
        self.validate()?;
        out.fill(0);
        put(out, 0, &MAGIC);
        put(out, 8, &self.size.to_le_bytes());
        out[16] = u8::from(self.sealed);
        out[17] = match self.parent_kind {
            ParentKind::RawFile => 0,
            ParentKind::SealedDelta => 1,
            ParentKind::DeviceDescriptor => 2,
        };
        let name = self.parent_name.as_bytes();
        // The name's length is at most 4024 after `validate`.
        put(out, 18, &(name.len() as u16).to_le_bytes());
        out[20] = u8::from(self.flush_policy == FlushPolicy::Sync);
        out[21] = u8::from(self.payload_cache == PayloadCache::PageCache);
        out[22] = self.level;
        out[23] = u8::from(self.part_kind == PartKind::RemoteDescriptor);
        out[24] = self.allocate_ahead;
        out[25] = u8::from(self.rebase);
        put(out, NAME_AT, name);
        if let Some(part) = &self.remote {
            put(out, REMOTE_AT, &part.digest);
            put(out, REMOTE_AT + 32, &part.first.to_le_bytes());
            put(out, REMOTE_AT + 36, &part.last.to_le_bytes());
        }
        let crc = crc_without(out, CRC_AT);
        put(out, CRC_AT, &crc.to_le_bytes());
        Ok(())
    }

    /// The header's 4096 bytes, after [`DeltaHeader::validate`].
    pub fn encode(&self) -> Result<Box<[u8; HEADER_LEN]>> {
        let mut out = Box::new([0u8; HEADER_LEN]);
        self.encode_into(&mut out)?;
        Ok(out)
    }

    /// Where each part of the file lies.
    pub const fn layout(&self) -> DeltaLayout {
        DeltaLayout::new(self.size)
    }

    /// The payload's offset in the file.
    pub const fn payload_offset(&self) -> u64 {
        self.layout().payload_offset
    }

    /// The file's exact length: the payload's end, or the map CRCs' end for a remote part's
    /// descriptor.
    pub const fn file_length(&self) -> u64 {
        let layout = self.layout();
        match self.part_kind {
            PartKind::Payload => layout.file_length(),
            PartKind::RemoteDescriptor => layout.descriptor_length(),
        }
    }

    /// Refuses a file whose length is not exactly [`DeltaHeader::file_length`]. Holes are
    /// allowed: the file is sparse.
    pub fn check_file_length(&self, length: u64) -> Result<()> {
        let expected = self.file_length();
        ensure!(
            length == expected,
            ValueSnafu {
                format: Format::Delta,
                field: "file_length",
                value: length,
                reason: if length < expected {
                    "the file is shorter than its header's size makes it"
                } else {
                    "the file is longer than its header's size makes it"
                },
            }
        );
        Ok(())
    }

    /// Refuses a parent whose logical size differs from this file's.
    pub fn check_parent_size(&self, parent_size: u64) -> Result<()> {
        ensure!(
            parent_size == self.size,
            ValueSnafu {
                format: Format::Chain,
                field: "size",
                value: parent_size,
                reason: "the parent's size differs from its child's",
            }
        );
        Ok(())
    }

    /// A file that names a part is sealed, and a descriptor names its part.
    fn check_part(&self) -> Result<()> {
        match &self.remote {
            None => {
                ensure!(
                    self.part_kind == PartKind::Payload,
                    ValueSnafu {
                        format: FORMAT,
                        field: "remote_digest",
                        value: 0u64,
                        reason: "a remote part's descriptor names no part",
                    }
                );
            }
            Some(part) => {
                ensure!(
                    self.sealed,
                    ValueSnafu {
                        format: FORMAT,
                        field: "sealed",
                        value: 0u64,
                        reason: "a file that names a remote part is not sealed",
                    }
                );
                ensure!(
                    part.first <= part.last,
                    ValueSnafu {
                        format: FORMAT,
                        field: "remote_last",
                        value: u64::from(part.last),
                        reason: "the last generation is before the first",
                    }
                );
            }
        }
        Ok(())
    }
}

/// A byte that is 0 or 1.
fn flag(byte: u8, field: &'static str) -> Result<bool> {
    match byte {
        0 => Ok(false),
        1 => Ok(true),
        other => bad_flag(field, other),
    }
}

fn bad_flag<T>(field: &'static str, value: u8) -> Result<T> {
    ValueSnafu {
        format: FORMAT,
        field,
        value: u64::from(value),
        reason: "the value is outside the field's table",
    }
    .fail()
}

#[cfg(test)]
#[path = "header.test.rs"]
mod tests;
