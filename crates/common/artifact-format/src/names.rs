//! Fields the documents share: object names, extents, bounded text and integers.

use std::fmt;

use agentrun_identity::{AssignedName, ObjectDigest, TenantId, Uuid};
use snafu::ResultExt;

use crate::error::{IdentitySnafu, Result, check_limit, invalid};
use crate::json::{Reader, Writer};

/// The longest media type, producer or other short text a document holds.
pub const MAX_SHORT_TEXT: usize = 256;

/// Parses 64 lower-case hexadecimal digits.
pub(crate) fn parse_hex32(text: &str) -> Option<[u8; 32]> {
    let bytes = text.as_bytes();
    if bytes.len() != 64 || !bytes.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut out = [0u8; 32];
    hex::decode_to_slice(bytes, &mut out).ok()?;
    Some(out)
}

/// Reads 64 lower-case hexadecimal digits.
pub(crate) fn read_hex32(r: &mut Reader<'_>, what: &'static str) -> Result<[u8; 32]> {
    let text = r.str()?;
    match parse_hex32(&text) {
        Some(bytes) => Ok(bytes),
        None => invalid(what, "not 64 lower-case hexadecimal digits"),
    }
}

/// Writes 64 lower-case hexadecimal digits.
pub(crate) fn write_hex32(w: &mut Writer, bytes: &[u8; 32]) {
    w.display(&HexDisplay(bytes));
}

struct HexDisplay<'a>(&'a [u8; 32]);

impl fmt::Display for HexDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

/// Reads an unsigned integer that must fit `T`.
pub(crate) fn read_uint<T: TryFrom<u64>>(r: &mut Reader<'_>, what: &'static str) -> Result<T> {
    let value = r.u64()?;
    match T::try_from(value) {
        Ok(v) => Ok(v),
        Err(_) => invalid(what, format!("{value} is out of range")),
    }
}

/// Reads text of 1 to `max` bytes.
pub(crate) fn read_text(r: &mut Reader<'_>, what: &'static str, max: usize) -> Result<String> {
    let text = r.string()?;
    check_text(what, &text, max)?;
    Ok(text)
}

/// Checks text of 1 to `max` bytes.
pub(crate) fn check_text(what: &'static str, text: &str, max: usize) -> Result<()> {
    if text.is_empty() || text.len() > max {
        return invalid(what, format!("must hold 1 to {max} bytes"));
    }
    Ok(())
}

/// Checks text of 1 to `max` printable ASCII bytes.
pub(crate) fn check_printable(what: &'static str, text: &str, max: usize) -> Result<()> {
    check_text(what, text, max)?;
    if !text.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
        return invalid(what, "must be printable ASCII");
    }
    Ok(())
}

/// Whether `value` is a power of two from `min` to `max`.
pub(crate) fn is_power_of_two_in(value: u64, min: u64, max: u64) -> bool {
    value.is_power_of_two() && (min..=max).contains(&value)
}

/// The name of one stored object: its content name (the SHA-256 of its bytes) or the name its
/// writer assigned.
///
/// Its text is `sha256:<hex>` or `uuid7:<tenant>-<uuid>` ([`fmt::Display`], [`ObjectName::parse`]).
/// Inside a chain document or a root's lists it is spelled as the digest's 64 hexadecimal
/// digits alone, or `uuid7-<tenant>-<uuid>` ([`ObjectName::parse_document`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObjectName {
    /// Named by the SHA-256 of its bytes.
    Content(ObjectDigest),
    /// Named by the writer of an object that a guest's writes made.
    Assigned(AssignedName),
}

impl ObjectName {
    /// Parses the spelling inside a document.
    pub fn parse_document(text: &str) -> Result<Self> {
        if let Some(rest) = text.strip_prefix("uuid7-") {
            let (Some(tenant), Some(b'-'), Some(uuid)) =
                (rest.get(..8), rest.as_bytes().get(8), rest.get(9..))
            else {
                return invalid("assigned name", "not uuid7-<tenant>-<uuid>");
            };
            let tenant = TenantId::parse(tenant).context(IdentitySnafu {
                what: "assigned name",
            })?;
            let uuid = Uuid::parse(uuid).context(IdentitySnafu {
                what: "assigned name",
            })?;
            let name = AssignedName::new(tenant, uuid).context(IdentitySnafu {
                what: "assigned name",
            })?;
            return Ok(ObjectName::Assigned(name));
        }
        match parse_hex32(text) {
            Some(bytes) => Ok(ObjectName::Content(ObjectDigest::from_bytes(bytes))),
            None => invalid(
                "object name",
                "neither 64 lower-case hexadecimal digits nor an assigned name",
            ),
        }
    }

    /// Parses the object name's own text, `sha256:<hex>` or `uuid7:<tenant>-<uuid>`.
    pub fn parse(text: &str) -> Result<Self> {
        if text.starts_with("uuid7:") {
            return AssignedName::parse(text)
                .map(ObjectName::Assigned)
                .context(IdentitySnafu {
                    what: "assigned name",
                });
        }
        ObjectDigest::parse(text)
            .map(ObjectName::Content)
            .context(IdentitySnafu {
                what: "object name",
            })
    }

    /// The content name, if the object is named by its bytes.
    pub fn content(&self) -> Option<ObjectDigest> {
        match self {
            ObjectName::Content(digest) => Some(*digest),
            ObjectName::Assigned(_) => None,
        }
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self> {
        let text = r.str()?;
        ObjectName::parse_document(&text)
    }

    pub(crate) fn write(&self, w: &mut Writer) {
        match self {
            ObjectName::Content(digest) => write_hex32(w, digest.as_bytes()),
            ObjectName::Assigned(name) => w.display(&DocumentAssigned(name)),
        }
    }
}

struct DocumentAssigned<'a>(&'a AssignedName);

impl fmt::Display for DocumentAssigned<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "uuid7-{}-{}", self.0.tenant(), self.0.uuid())
    }
}

impl fmt::Display for ObjectName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ObjectName::Content(digest) => fmt::Display::fmt(digest, f),
            ObjectName::Assigned(name) => fmt::Display::fmt(name, f),
        }
    }
}

/// A byte range: `{offset, length}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Extent {
    /// The first byte.
    pub offset: u64,
    /// The number of bytes.
    pub length: u64,
}

impl Extent {
    /// The byte after the last, if it is representable.
    pub fn end(&self) -> Option<u64> {
        self.offset.checked_add(self.length)
    }

    pub(crate) fn read(r: &mut Reader<'_>, what: &'static str) -> Result<Self> {
        let mut m = r.object()?;
        r.key(&mut m, "offset")?;
        let offset = r.u64()?;
        r.key(&mut m, "length")?;
        let length = r.u64()?;
        r.end_object(m)?;
        let extent = Extent { offset, length };
        if extent.end().is_none() {
            return invalid(what, "ends past 2^64");
        }
        Ok(extent)
    }

    pub(crate) fn write(&self, w: &mut Writer) {
        w.begin_object();
        w.key("offset");
        w.u64(self.offset);
        w.key("length");
        w.u64(self.length);
        w.end_object();
    }
}

/// An object named with its size: `{digest, size}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SizedObject {
    /// The object's name (the key `digest`).
    pub name: ObjectName,
    /// Its size in bytes.
    pub size: u64,
}

/// The largest object a document names: 4 TiB, above a guest's memory and a disk's layer. What a
/// reader keeps for an object grows with its size, so a size that is a mistake is refused here.
pub const MAX_OBJECT_BYTES: u64 = 4 << 40;

impl SizedObject {
    /// Checks the object's size.
    pub(crate) fn validate(&self) -> Result<()> {
        check_limit("an object", self.size, MAX_OBJECT_BYTES)
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut m = r.object()?;
        r.key(&mut m, "digest")?;
        let name = ObjectName::read(r)?;
        r.key(&mut m, "size")?;
        let size = r.u64()?;
        r.end_object(m)?;
        Ok(SizedObject { name, size })
    }

    pub(crate) fn write(&self, w: &mut Writer) {
        w.begin_object();
        w.key("digest");
        self.name.write(w);
        w.key("size");
        w.u64(self.size);
        w.end_object();
    }
}

/// An object a chain document names: `{media_type, digest, size}`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChainObject {
    /// Its media type, 1 to 256 bytes.
    pub media_type: String,
    /// The object's name (the key `digest`).
    pub name: ObjectName,
    /// Its size in bytes.
    pub size: u64,
}

impl ChainObject {
    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut m = r.object()?;
        r.key(&mut m, "media_type")?;
        let media_type = read_text(r, "media type", MAX_SHORT_TEXT)?;
        r.key(&mut m, "digest")?;
        let name = ObjectName::read(r)?;
        r.key(&mut m, "size")?;
        let size = r.u64()?;
        r.end_object(m)?;
        Ok(ChainObject {
            media_type,
            name,
            size,
        })
    }

    pub(crate) fn validate(&self) -> Result<()> {
        check_text("media type", &self.media_type, MAX_SHORT_TEXT)?;
        check_limit("an object", self.size, MAX_OBJECT_BYTES)
    }

    pub(crate) fn write(&self, w: &mut Writer) {
        w.begin_object();
        w.key("media_type");
        w.str(&self.media_type);
        w.key("digest");
        self.name.write(w);
        w.key("size");
        w.u64(self.size);
        w.end_object();
    }
}

#[cfg(test)]
#[path = "names.test.rs"]
mod tests;
