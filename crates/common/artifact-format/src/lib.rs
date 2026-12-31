//! Every portable format as data: manifests, closures, chain documents, roots, image-reads
//! documents, chunks, bitmaps.
//!
//! Each format has an encoder and a decoder that validates what it reads; none performs I/O.
//! A document (a manifest, a disk or memory chain document) is frozen by validation and
//! encoding into a [`Frozen`], the only holder of its digest. Every JSON document is compact
//! JSON with its keys in a fixed order ([`json`]), so its bytes are its one spelling.

#![forbid(unsafe_code)]

mod bitmap;
mod chunk;
mod compression;
mod crc;
mod disk_chain;
mod error;
mod frozen;
mod image_reads;
pub mod json;
mod manifest;
mod memory_chain;
mod names;
mod node_class;
pub mod profile;
mod recovery;
mod roles;
mod root;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod version;
mod zero;

pub use bitmap::GenerationBitmap;
pub use chunk::{CHUNK_RECORD_BYTES, ChunkRecord, PUBLICATION_CHUNK_BYTES};
pub use compression::Compression;
pub use crc::{crc32c, crc32c_append, crc32c_raw};
pub use disk_chain::{
    AssemblyDigest, BootstrapExtent, CHAIN_MAJOR, DiskChainDocument, DiskLayer, INDEX_ENTRY_BYTES,
    MAX_BOOTSTRAP_BYTES, MAX_CHAIN_DOCUMENT_BYTES, MAX_DISK_PREFETCH, MAX_INDEX_ENTRIES,
    MAX_INLINE_BOOTSTRAP_BYTES, MAX_LAYERS, WRITABLE_UPPER,
};
pub use error::{FormatError, Refusal, Result};
pub use frozen::Frozen;
pub use image_reads::{
    IMAGE_READ_BLOCK, IMAGE_READS_MAJOR, ImageReads, ImageRecord, MAX_IMAGE_READS,
    MAX_IMAGE_READS_BYTES, MAX_IMAGE_READS_IMAGES,
};
pub use manifest::{
    ArtifactKind, Blob, MANIFEST_VERSION, MAX_ARTIFACT_BYTES, MAX_BLOB_BYTES, MAX_BLOB_NAME_BYTES,
    MAX_BLOBS, MAX_MANIFEST_BYTES, Manifest, check_blob_name,
};
pub use memory_chain::{
    FRAME_BYTES, FrameCodec, Generation, GenerationData, MAX_FRAMES, MAX_GENERATIONS,
    MAX_GUEST_MEMORY, MAX_MEMORY_PREFETCH, MAX_STATE_BYTES, MemoryChainDocument, PAGE_SIZE,
    PageRun, Region, VmmIdentity, empty_bitmap_name,
};
pub use names::{ChainObject, Extent, MAX_OBJECT_BYTES, MAX_SHORT_TEXT, ObjectName, SizedObject};
pub use node_class::{
    FAMILY_SEPARATOR, MAX_FAMILY_BYTES, MAX_REVISION, NodeClass, RestoreFormat, StateFamily, Virt,
};
pub use profile::{Bootstrap, DESKTOP_FRAMEBUFFER_BYTES, GuestOperation, GuestProfile};
pub use recovery::RecoveryBinding;
pub use roles::{
    Architecture, Boot, FilesystemProfile, Firmware, MAX_DIRECT_PATH_BYTES, MAX_DIRECT_SUBTREES,
    MAX_OVERLAY_LAYERS, Os, Platform, RESERVED_DIRECT_PATHS, RUNTIME_CAPABILITY_PREFIX, RootRole,
    Runtime, SectorGeometry, VmShape, check_direct,
};
pub use root::{
    AgentVersion, ChainRef, ChainedFile, Closure, CopyEntry, DecodedRoot,
    MAX_DESCRIPTOR_PATH_BYTES, MAX_ROOT_BYTES, PublicationRoot, ROOT_VERSION, RawJson, RootfsBase,
    root_name,
};
pub use version::{CHAIN_BLOB, VersionImages};
pub use zero::is_zero;
