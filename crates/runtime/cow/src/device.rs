//! The device descriptor (`ARCDB001`), which binds a writer to one incarnation of a read-only
//! block device, and the device record (`ARCDR001`), which has its layout and names no device.
//!
//! ```text
//! 0..8    magic             8..16   size              16..24  device_number
//! 24..32  disk_sequence     32..64  content           64..66  name_len
//! 66..70  metadata_len      70..76  reserved          76..80  header_crc
//! 80..    name, then metadata_len bytes of opaque node metadata
//! ```
//!
//! The header CRC covers bytes `0..80 + name_len` with its own field read as zero. A reader of a
//! descriptor reads only the fixed header and the name, never the metadata.

use snafu::ensure;

use crate::codec::{
    array, check_file_name, check_len, check_magic, check_size, check_zero, crc_without, file_name,
    put, to_usize, u16_at, u32_at, u64_at,
};
use crate::error::{ChecksumSnafu, Format, Result, ValueSnafu};

/// The magic of a device descriptor.
pub const DESCRIPTOR_MAGIC: [u8; 8] = *b"ARCDB001";
/// The magic of a device record.
pub const RECORD_MAGIC: [u8; 8] = *b"ARCDR001";
/// The largest opaque node metadata after the header: 64 MiB.
pub const MAX_METADATA: u32 = 64 << 20;
/// The longest device alias name: one file name.
pub const MAX_DEVICE_NAME: usize = 255;
/// The fixed header's length, before the name.
pub const DEVICE_HEADER: usize = 80;

const NAME_LEN_AT: usize = 64;
const METADATA_LEN_AT: usize = 66;
const CRC_AT: usize = 76;

/// A device descriptor: a node-local file whose inode is a lease anchor for one incarnation of
/// a read-only block device.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeviceDescriptor {
    /// The device's size: 1 to `MAX_SIZE`, a multiple of 4096.
    pub size: u64,
    /// The block device's `dev_t`.
    pub device_number: u64,
    /// The kernel's disk sequence number of the device; never zero.
    pub disk_sequence: u64,
    /// The logical content identity: the assembly digest of the chain the device serves.
    pub content: [u8; 32],
    /// The device alias name in the descriptor's chain directory.
    pub name: String,
    /// The length of the opaque node metadata after the header, at most 64 MiB.
    pub metadata_len: u32,
}

/// A device record: a descriptor's layout with a zero device number, sequence and name. It names
/// no device, so it is no lease.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeviceRecord {
    /// The device's size: 1 to `MAX_SIZE`, a multiple of 4096.
    pub size: u64,
    /// The logical content identity.
    pub content: [u8; 32],
    /// The length of the opaque node metadata after the header, at most 64 MiB.
    pub metadata_len: u32,
}

/// The fields both layouts share, as they lie in the bytes.
struct Fields<'a> {
    size: u64,
    device_number: u64,
    disk_sequence: u64,
    content: [u8; 32],
    name: &'a [u8],
    metadata_len: u32,
}

impl DeviceDescriptor {
    /// Decodes and validates a descriptor's header and name from the start of `bytes`; anything
    /// after the name (the metadata) is not read.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let format = Format::DeviceDescriptor;
        let fields = decode_fields(format, &DESCRIPTOR_MAGIC, bytes)?;
        let name = file_name(format, "name", fields.name, MAX_DEVICE_NAME)?.to_owned();
        let descriptor = DeviceDescriptor {
            size: fields.size,
            device_number: fields.device_number,
            disk_sequence: fields.disk_sequence,
            content: fields.content,
            name,
            metadata_len: fields.metadata_len,
        };
        descriptor.validate()?;
        Ok(descriptor)
    }

    /// Checks every rule a descriptor keeps, as [`DeviceDescriptor::decode`] does.
    pub fn validate(&self) -> Result<()> {
        let format = Format::DeviceDescriptor;
        check_file_name(format, "name", &self.name, MAX_DEVICE_NAME)?;
        check_common(format, self.size, &self.content, self.metadata_len)?;
        ensure!(
            self.disk_sequence != 0,
            ValueSnafu {
                format,
                field: "disk_sequence",
                value: 0u64,
                reason: "a device has a non-zero disk sequence number",
            }
        );
        Ok(())
    }

    /// The header and the name, after [`DeviceDescriptor::validate`]; the caller writes the
    /// metadata after them.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        Ok(encode_fields(
            &DESCRIPTOR_MAGIC,
            &Fields {
                size: self.size,
                device_number: self.device_number,
                disk_sequence: self.disk_sequence,
                content: self.content,
                name: self.name.as_bytes(),
                metadata_len: self.metadata_len,
            },
        ))
    }

    /// The length of the header and the name: where the metadata starts.
    pub fn header_len(&self) -> usize {
        DEVICE_HEADER + self.name.len()
    }

    /// The metadata of a whole descriptor file, which must end right after it.
    pub fn metadata<'a>(&self, file: &'a [u8]) -> Result<&'a [u8]> {
        metadata(
            Format::DeviceDescriptor,
            self.header_len(),
            self.metadata_len,
            file,
        )
    }
}

impl DeviceRecord {
    /// Decodes and validates a record's header from the start of `bytes`; the metadata after
    /// it is not read.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let format = Format::DeviceRecord;
        let fields = decode_fields(format, &RECORD_MAGIC, bytes)?;
        for (field, value) in [
            ("device_number", fields.device_number),
            ("disk_sequence", fields.disk_sequence),
            ("name", fields.name.len() as u64),
        ] {
            ensure!(
                value == 0,
                ValueSnafu {
                    format,
                    field,
                    value,
                    reason: "a device record names no device",
                }
            );
        }
        let record = DeviceRecord {
            size: fields.size,
            content: fields.content,
            metadata_len: fields.metadata_len,
        };
        record.validate()?;
        Ok(record)
    }

    /// Checks every rule a record keeps, as [`DeviceRecord::decode`] does.
    pub fn validate(&self) -> Result<()> {
        check_common(
            Format::DeviceRecord,
            self.size,
            &self.content,
            self.metadata_len,
        )
    }

    /// The header, after [`DeviceRecord::validate`]; the caller writes the metadata after it.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        Ok(encode_fields(
            &RECORD_MAGIC,
            &Fields {
                size: self.size,
                device_number: 0,
                disk_sequence: 0,
                content: self.content,
                name: &[],
                metadata_len: self.metadata_len,
            },
        ))
    }

    /// The metadata of a whole record file, which must end right after it.
    pub fn metadata<'a>(&self, file: &'a [u8]) -> Result<&'a [u8]> {
        metadata(Format::DeviceRecord, DEVICE_HEADER, self.metadata_len, file)
    }
}

impl From<&DeviceDescriptor> for DeviceRecord {
    /// The record a hold keeps in place of a descriptor link: the same content, no device.
    fn from(descriptor: &DeviceDescriptor) -> Self {
        DeviceRecord {
            size: descriptor.size,
            content: descriptor.content,
            metadata_len: descriptor.metadata_len,
        }
    }
}

fn decode_fields<'a>(format: Format, magic: &[u8; 8], bytes: &'a [u8]) -> Result<Fields<'a>> {
    check_len(format, "header", bytes.len(), DEVICE_HEADER)?;
    check_magic(format, array(bytes, 0), magic, 3)?;
    let name_len = usize::from(u16_at(bytes, NAME_LEN_AT));
    let end = DEVICE_HEADER + name_len;
    check_len(format, "name", bytes.len(), end)?;
    let stored = u32_at(bytes, CRC_AT);
    let computed = crc_without(&bytes[..end], CRC_AT);
    ensure!(
        stored == computed,
        ChecksumSnafu {
            format,
            field: "header_crc",
            stored,
            computed,
        }
    );
    check_zero(format, "reserved", &bytes[70..CRC_AT], 70)?;
    Ok(Fields {
        size: u64_at(bytes, 8),
        device_number: u64_at(bytes, 16),
        disk_sequence: u64_at(bytes, 24),
        content: array(bytes, 32),
        name: &bytes[DEVICE_HEADER..end],
        metadata_len: u32_at(bytes, METADATA_LEN_AT),
    })
}

fn encode_fields(magic: &[u8; 8], fields: &Fields<'_>) -> Vec<u8> {
    let mut out = vec![0u8; DEVICE_HEADER + fields.name.len()];
    put(&mut out, 0, magic);
    put(&mut out, 8, &fields.size.to_le_bytes());
    put(&mut out, 16, &fields.device_number.to_le_bytes());
    put(&mut out, 24, &fields.disk_sequence.to_le_bytes());
    put(&mut out, 32, &fields.content);
    // A validated name is at most 255 bytes.
    put(
        &mut out,
        NAME_LEN_AT,
        &(fields.name.len() as u16).to_le_bytes(),
    );
    put(
        &mut out,
        METADATA_LEN_AT,
        &fields.metadata_len.to_le_bytes(),
    );
    put(&mut out, DEVICE_HEADER, fields.name);
    let crc = crc_without(&out, CRC_AT);
    put(&mut out, CRC_AT, &crc.to_le_bytes());
    out
}

fn check_common(format: Format, size: u64, content: &[u8; 32], metadata_len: u32) -> Result<()> {
    check_size(format, size)?;
    ensure!(
        *content != [0; 32],
        ValueSnafu {
            format,
            field: "content",
            value: 0u64,
            reason: "the content digest is all zero",
        }
    );
    ensure!(
        metadata_len <= MAX_METADATA,
        ValueSnafu {
            format,
            field: "metadata_len",
            value: u64::from(metadata_len),
            reason: "the metadata is above 64 MiB",
        }
    );
    Ok(())
}

fn metadata(format: Format, header_len: usize, metadata_len: u32, file: &[u8]) -> Result<&[u8]> {
    let end = header_len + to_usize(format, "metadata_len", u64::from(metadata_len))?;
    ensure!(
        file.len() == end,
        ValueSnafu {
            format,
            field: "file_length",
            value: file.len() as u64,
            reason: "the file does not end right after its metadata",
        }
    );
    Ok(&file[header_len..])
}

#[cfg(test)]
#[path = "device.test.rs"]
mod tests;
