//! The disk chain document and its assembly digest.

use std::fmt;

use agentrun_identity::{ChainIdentity, ObjectDigest};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use sha2::{Digest, Sha256};

use crate::error::{Result, VersionSnafu, check_limit, invalid};
use crate::frozen::Frozen;
use crate::json::{Reader, Writer};
use crate::names::{
    Extent, MAX_OBJECT_BYTES, MAX_SHORT_TEXT, ObjectName, check_printable, is_power_of_two_in,
    read_hex32, read_text, read_uint, write_hex32,
};
use crate::roles::{FilesystemProfile, RootRole};

/// The major of the chain documents this crate reads and writes.
pub const CHAIN_MAJOR: u16 = 2;
/// The largest encoded chain document.
pub const MAX_CHAIN_DOCUMENT_BYTES: usize = 1 << 20;
/// The most layers of a disk chain.
pub const MAX_LAYERS: usize = 128;
/// The most index entries of one layer.
pub const MAX_INDEX_ENTRIES: u64 = 67_108_864;
/// The most bootstrap bytes of a chain.
pub const MAX_BOOTSTRAP_BYTES: u64 = 256 << 20;
/// The most bootstrap bytes a document carries inline.
pub const MAX_INLINE_BOOTSTRAP_BYTES: u64 = 256 << 10;
/// The most recorded prefetch ranges.
pub const MAX_DISK_PREFETCH: usize = 4096;
/// The bytes of one segment mapping in a layer's index.
pub const INDEX_ENTRY_BYTES: u64 = 16;
/// The smallest layer file: its header and its trailer.
pub const MIN_LAYER_BYTES: u64 = 8192;

/// The only writable upper format: the local writer's sparse bitmap and write-ahead log.
pub const WRITABLE_UPPER: &str = "sparse_bitmap_wal";

/// One layer of a disk chain, as the document names it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DiskLayer {
    /// The object's media type.
    pub media_type: String,
    /// The object (the key `digest`).
    pub name: ObjectName,
    /// The object's size.
    pub encoded_size: u64,
    /// The layer file's extent inside the object (a tar archive).
    pub payload: Extent,
    /// The decoded layer file's size.
    pub layer_size: u64,
    /// The extent of the layer's index in the decoded layer file.
    pub index: Extent,
    /// The number of segment mappings of the index.
    pub index_entries: u64,
}

impl DiskLayer {
    fn validate(&self) -> Result<()> {
        check_printable("a layer's media type", &self.media_type, MAX_SHORT_TEXT)?;
        check_limit("a layer's object", self.encoded_size, MAX_OBJECT_BYTES)?;
        if self.payload.length == 0 {
            return invalid("a layer", "an empty payload");
        }
        if self.layer_size < MIN_LAYER_BYTES {
            return invalid(
                "a layer",
                "a layer file shorter than its header and trailer",
            );
        }
        if !(1..=MAX_INDEX_ENTRIES).contains(&self.index_entries) {
            return invalid(
                "a layer",
                format!(
                    "{} index entries, not 1 to {MAX_INDEX_ENTRIES}",
                    self.index_entries
                ),
            );
        }
        if self.index.length != INDEX_ENTRY_BYTES * self.index_entries {
            return invalid("a layer", "an index length that is not 16 bytes per entry");
        }
        if self.payload.end().is_none_or(|end| end > self.encoded_size) {
            return invalid("a layer", "a payload past the object's end");
        }
        if self.index.end().is_none_or(|end| end > self.layer_size) {
            return invalid("a layer", "an index past the layer's end");
        }
        Ok(())
    }

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut m = r.object()?;
        r.key(&mut m, "media_type")?;
        let media_type = read_text(r, "a layer's media type", MAX_SHORT_TEXT)?;
        r.key(&mut m, "digest")?;
        let name = ObjectName::read(r)?;
        r.key(&mut m, "encoded_size")?;
        let encoded_size = r.u64()?;
        r.key(&mut m, "payload")?;
        let payload = Extent::read(r, "a layer's payload")?;
        r.key(&mut m, "layer_size")?;
        let layer_size = r.u64()?;
        r.key(&mut m, "index")?;
        let index = Extent::read(r, "a layer's index")?;
        r.key(&mut m, "index_entries")?;
        let index_entries = r.u64()?;
        r.end_object(m)?;
        Ok(DiskLayer {
            media_type,
            name,
            encoded_size,
            payload,
            layer_size,
            index,
            index_entries,
        })
    }

    fn write(&self, w: &mut Writer) {
        w.begin_object();
        w.key("media_type");
        w.str(&self.media_type);
        w.key("digest");
        self.name.write(w);
        w.key("encoded_size");
        w.u64(self.encoded_size);
        w.key("payload");
        self.payload.write(w);
        w.key("layer_size");
        w.u64(self.layer_size);
        w.key("index");
        self.index.write(w);
        w.key("index_entries");
        w.u64(self.index_entries);
        w.end_object();
    }
}

/// An extent a node must hold before a guest's first read: `{object, extent, bytes?}`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BootstrapExtent {
    /// The object.
    pub object: ObjectName,
    /// The extent inside it.
    pub extent: Extent,
    /// The extent's bytes, where the document carries them.
    pub bytes: Option<Vec<u8>>,
}

/// A disk chain document (major 2): the layers of a disk, base first, and how to read them.
///
/// Its encoding is compact JSON with keys in the order of the struct's fields (`name` as
/// `digest`); its identity is the SHA-256 of that encoding ([`Frozen::identity`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskChainDocument {
    /// The oldest reader major that may read the document; at most 2.
    pub minimum_reader_major: u16,
    /// Lineage: the image or parent checkpoint this chain derives from; no reader compares it.
    pub subject: ObjectDigest,
    /// A power of two from 512 to 65,536.
    pub logical_block_size: u32,
    /// The disk's size: above 0, a multiple of the block size.
    pub virtual_size: u64,
    /// The image's filesystem, as its superblock describes it.
    pub filesystem: FilesystemProfile,
    /// The image's role.
    pub root: RootRole,
    /// The layers, base first.
    pub lowers: Vec<DiskLayer>,
    /// The local writer's alignment: a power of two, at least the block size.
    pub writable_upper_alignment: u32,
    /// The deepest chain the producer qualified.
    pub max_layer_depth: u16,
    /// The producer build: 1 to 256 printable ASCII bytes.
    pub producer: String,
    /// The extents a node holds before the first guest read; at least one.
    pub bootstrap: Vec<BootstrapExtent>,
    /// Advisory recorded first reads of the disk; the key is left out when empty.
    pub prefetch: Vec<Extent>,
}

impl DiskChainDocument {
    /// Validates and encodes the document.
    pub fn freeze(self) -> Result<Frozen<DiskChainDocument>> {
        self.validate()?;
        let mut w = Writer::with_capacity(1024 + 400 * self.lowers.len());
        self.write(&mut w);
        let bytes = w.into_bytes();
        check_limit(
            "a disk chain document",
            bytes.len() as u64,
            MAX_CHAIN_DOCUMENT_BYTES as u64,
        )?;
        Ok(Frozen::new(self, bytes))
    }

    /// Decodes and validates document bytes, keeping them: the reader accepts one spelling,
    /// so it never re-encodes to check them.
    pub fn decode(bytes: &[u8]) -> Result<Frozen<DiskChainDocument>> {
        check_limit(
            "a disk chain document",
            bytes.len() as u64,
            MAX_CHAIN_DOCUMENT_BYTES as u64,
        )?;
        let mut r = Reader::new(bytes)?;
        let document = DiskChainDocument::read(&mut r)?;
        r.finish()?;
        document.validate()?;
        Ok(Frozen::new(document, bytes.to_vec()))
    }

    /// Checks every rule of the document.
    pub fn validate(&self) -> Result<()> {
        if self.minimum_reader_major > CHAIN_MAJOR {
            return VersionSnafu {
                what: "a disk chain document's minimum reader",
                version: u64::from(self.minimum_reader_major),
            }
            .fail();
        }
        let block = u64::from(self.logical_block_size);
        if !is_power_of_two_in(block, 512, 65_536) {
            return invalid(
                "a disk chain document",
                "a block size that is not a power of two from 512 to 65,536",
            );
        }
        if self.virtual_size == 0 || !self.virtual_size.is_multiple_of(block) {
            return invalid(
                "a disk chain document",
                "a virtual size that is zero or not a multiple of the block size",
            );
        }
        self.filesystem.validate()?;
        self.root.validate()?;
        self.root.check_filesystem(&self.filesystem)?;
        let depth = usize::from(self.max_layer_depth).min(MAX_LAYERS);
        if self.lowers.is_empty() || self.lowers.len() > depth {
            return invalid(
                "a disk chain document",
                format!("{} layers, not 1 to {depth}", self.lowers.len()),
            );
        }
        for layer in &self.lowers {
            layer.validate()?;
        }
        if !is_power_of_two_in(
            u64::from(self.writable_upper_alignment),
            block,
            u64::from(u32::MAX),
        ) {
            return invalid(
                "a disk chain document",
                "an upper alignment that is not a power of two at least the block size",
            );
        }
        check_printable("a producer", &self.producer, MAX_SHORT_TEXT)?;
        self.validate_bootstrap()?;
        if self.prefetch.len() > MAX_DISK_PREFETCH {
            return invalid("a disk chain document", "more than 4,096 prefetch ranges");
        }
        for range in &self.prefetch {
            if range.length == 0 || range.end().is_none_or(|end| end > self.virtual_size) {
                return invalid(
                    "a disk chain document",
                    "a prefetch range empty or past the disk",
                );
            }
        }
        Ok(())
    }

    fn validate_bootstrap(&self) -> Result<()> {
        if self.bootstrap.is_empty() {
            return invalid("a disk chain document", "no bootstrap extent");
        }
        let inline = self.bootstrap.iter().filter(|b| b.bytes.is_some()).count();
        if inline != 0 && inline != self.bootstrap.len() {
            return invalid(
                "a disk chain document",
                "bootstrap bytes carried for some extents and not others",
            );
        }
        let mut total: u64 = 0;
        for extent in &self.bootstrap {
            // An extent that opens no layer of this chain hides that the layer it was meant for
            // opens with requests of its own.
            let layer = (self.lowers.iter()).find(|layer| layer.name == extent.object);
            let Some(layer) = layer else {
                return invalid(
                    "a disk chain document",
                    "a bootstrap extent of an object that is none of its layers",
                );
            };
            if extent.extent.length == 0
                || (extent.extent.end()).is_none_or(|end| end > layer.encoded_size)
            {
                return invalid(
                    "a disk chain document",
                    "a bootstrap extent empty or past its object",
                );
            }
            total = total.saturating_add(extent.extent.length);
            if let Some(bytes) = &extent.bytes
                && bytes.len() as u64 != extent.extent.length
            {
                return invalid(
                    "a disk chain document",
                    "inline bootstrap bytes of another length than their extent",
                );
            }
        }
        check_limit("a chain's bootstrap", total, MAX_BOOTSTRAP_BYTES)?;
        if inline != 0 {
            check_limit("inline bootstrap bytes", total, MAX_INLINE_BOOTSTRAP_BYTES)?;
            if matches!(
                self.root,
                RootRole::OverlayLower | RootRole::OverlayMetadata { .. }
            ) {
                return invalid(
                    "a disk chain document",
                    "inline bootstrap bytes in a layer or an image of metadata",
                );
            }
        }
        Ok(())
    }

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut m = r.object()?;
        r.key(&mut m, "major")?;
        let major = r.u64()?;
        if major != u64::from(CHAIN_MAJOR) {
            return VersionSnafu {
                what: "a disk chain document",
                version: major,
            }
            .fail();
        }
        r.key(&mut m, "minimum_reader_major")?;
        let minimum_reader_major = read_uint(r, "minimum_reader_major")?;
        r.key(&mut m, "subject")?;
        let subject = ObjectDigest::from_bytes(read_hex32(r, "a subject")?);
        r.key(&mut m, "logical_block_size")?;
        let logical_block_size = read_uint(r, "logical_block_size")?;
        r.key(&mut m, "virtual_size")?;
        let virtual_size = r.u64()?;
        r.key(&mut m, "filesystem")?;
        let filesystem = FilesystemProfile::read(r)?;
        r.key(&mut m, "root")?;
        let root = RootRole::read(r)?;
        r.key(&mut m, "lowers")?;
        let mut lowers = Vec::new();
        let mut e = r.array()?;
        while r.next_element(&mut e)? {
            if lowers.len() == MAX_LAYERS {
                return invalid("a disk chain document", "more than 128 layers");
            }
            lowers.push(DiskLayer::read(r)?);
        }
        r.key(&mut m, "writable_upper")?;
        if r.str()? != WRITABLE_UPPER {
            return invalid("a disk chain document", "an unknown writable upper format");
        }
        r.key(&mut m, "writable_upper_alignment")?;
        let writable_upper_alignment = read_uint(r, "writable_upper_alignment")?;
        r.key(&mut m, "max_layer_depth")?;
        let max_layer_depth = read_uint(r, "max_layer_depth")?;
        r.key(&mut m, "producer")?;
        let producer = r.string()?;
        r.key(&mut m, "bootstrap")?;
        let bootstrap = read_bootstrap(r)?;
        let mut prefetch = Vec::new();
        if r.optional_key(&mut m, "prefetch")? {
            let mut e = r.array()?;
            while r.next_element(&mut e)? {
                if prefetch.len() == MAX_DISK_PREFETCH {
                    return invalid("a disk chain document", "more than 4,096 prefetch ranges");
                }
                let mut p = r.object()?;
                r.key(&mut p, "logical")?;
                prefetch.push(Extent::read(r, "a prefetch range")?);
                r.end_object(p)?;
            }
            if prefetch.is_empty() {
                return invalid(
                    "a disk chain document",
                    "an empty prefetch is left out, not written",
                );
            }
        }
        r.end_object(m)?;
        Ok(DiskChainDocument {
            minimum_reader_major,
            subject,
            logical_block_size,
            virtual_size,
            filesystem,
            root,
            lowers,
            writable_upper_alignment,
            max_layer_depth,
            producer,
            bootstrap,
            prefetch,
        })
    }

    fn write(&self, w: &mut Writer) {
        w.begin_object();
        w.key("major");
        w.u64(CHAIN_MAJOR.into());
        w.key("minimum_reader_major");
        w.u64(self.minimum_reader_major.into());
        w.key("subject");
        write_hex32(w, self.subject.as_bytes());
        self.write_geometry(w);
        w.key("filesystem");
        self.filesystem.write(w);
        w.key("root");
        self.root.write(w);
        self.write_lowers(w);
        w.key("writable_upper");
        w.str(WRITABLE_UPPER);
        w.key("writable_upper_alignment");
        w.u64(self.writable_upper_alignment.into());
        w.key("max_layer_depth");
        w.u64(self.max_layer_depth.into());
        w.key("producer");
        w.str(&self.producer);
        w.key("bootstrap");
        w.begin_array();
        for extent in &self.bootstrap {
            w.element();
            w.begin_object();
            w.key("object");
            extent.object.write(w);
            w.key("extent");
            extent.extent.write(w);
            if let Some(bytes) = &extent.bytes {
                w.key("bytes");
                w.str(&STANDARD.encode(bytes));
            }
            w.end_object();
        }
        w.end_array();
        if !self.prefetch.is_empty() {
            w.key("prefetch");
            w.begin_array();
            for range in &self.prefetch {
                w.element();
                w.begin_object();
                w.key("logical");
                range.write(w);
                w.end_object();
            }
            w.end_array();
        }
        w.end_object();
    }

    fn write_geometry(&self, w: &mut Writer) {
        w.key("logical_block_size");
        w.u64(self.logical_block_size.into());
        w.key("virtual_size");
        w.u64(self.virtual_size);
    }

    fn write_lowers(&self, w: &mut Writer) {
        w.key("lowers");
        w.begin_array();
        for layer in &self.lowers {
            w.element();
            layer.write(w);
        }
        w.end_array();
    }

    /// The assembly digest: `sha256:` of `agentrun-disk-assembly`, a NUL byte, and the compact
    /// JSON of `{major, logical_block_size, virtual_size, lowers}`. Two documents of one
    /// assembly read as the same disk.
    pub fn assembly_digest(&self) -> AssemblyDigest {
        let mut w = Writer::with_capacity(128 + 400 * self.lowers.len());
        w.begin_object();
        w.key("major");
        w.u64(CHAIN_MAJOR.into());
        self.write_geometry(&mut w);
        self.write_lowers(&mut w);
        w.end_object();
        let mut hasher = Sha256::new();
        hasher.update(ASSEMBLY_DOMAIN);
        hasher.update(w.as_bytes());
        AssemblyDigest(hasher.finalize().into())
    }

    /// The assembly digest of each run of the chain's lowest layers, that of `n` layers at `n - 1`:
    /// the last is the document's own. Each layer is written and hashed once, however many runs
    /// it is in.
    pub fn lowest_assemblies(&self) -> Vec<AssemblyDigest> {
        let mut w = Writer::with_capacity(128 + 400 * self.lowers.len());
        w.begin_object();
        w.key("major");
        w.u64(CHAIN_MAJOR.into());
        self.write_geometry(&mut w);
        w.key("lowers");
        w.begin_array();
        let mut hasher = Sha256::new();
        hasher.update(ASSEMBLY_DOMAIN);
        let mut hashed = 0;
        let mut assemblies = Vec::with_capacity(self.lowers.len());
        for layer in &self.lowers {
            w.element();
            layer.write(&mut w);
            hasher.update(w.as_bytes().get(hashed..).unwrap_or_default());
            hashed = w.as_bytes().len();
            let mut whole = hasher.clone();
            whole.update(b"]}");
            assemblies.push(AssemblyDigest(whole.finalize().into()));
        }
        assemblies
    }
}

/// What the input of an assembly digest begins with.
const ASSEMBLY_DOMAIN: &[u8] = b"agentrun-disk-assembly\0";

fn read_bootstrap(r: &mut Reader<'_>) -> Result<Vec<BootstrapExtent>> {
    let mut out = Vec::new();
    let mut e = r.array()?;
    while r.next_element(&mut e)? {
        let mut b = r.object()?;
        r.key(&mut b, "object")?;
        let object = ObjectName::read(r)?;
        r.key(&mut b, "extent")?;
        let extent = Extent::read(r, "a bootstrap extent")?;
        let bytes = if r.optional_key(&mut b, "bytes")? {
            let text = r.str()?;
            match STANDARD.decode(text.as_bytes()) {
                // Standard base64 with padding has one spelling of given bytes once
                // re-encoding agrees.
                Ok(bytes) if STANDARD.encode(&bytes) == *text => Some(bytes),
                _ => return invalid("a bootstrap extent", "bytes that are not standard base64"),
            }
        } else {
            None
        };
        r.end_object(b)?;
        out.push(BootstrapExtent {
            object,
            extent,
            bytes,
        });
    }
    Ok(out)
}

impl Frozen<DiskChainDocument> {
    /// The chain's identity: the SHA-256 of the encoding.
    pub fn identity(&self) -> ChainIdentity {
        ChainIdentity::from_bytes(self.sha256())
    }
}

/// The digest of what decides a disk's bytes: its major, block size, virtual size and layers.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AssemblyDigest([u8; 32]);

impl AssemblyDigest {
    /// The digest's 32 bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for AssemblyDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "sha256:")?;
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for AssemblyDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AssemblyDigest({self})")
    }
}

#[cfg(test)]
#[path = "disk_chain.test.rs"]
mod tests;
