//! Builds of template images.
//!
//! - [`apply_layer`] applies OCI image layers, in order and with their whiteouts, to a
//!   [`StagingTree`]: an image's filesystem in memory, every path resolved inside its root,
//!   with file data in a [`ContentStore`].
//! - [`erofs`] writes a tree as an EROFS image (file data never inlined and block-aligned, so a
//!   guest can map it directly), reads one back, merges layers into an image of metadata and
//!   checks one against its layers.
//! - [`OverlayRoot`] builds a template's overlay root: one layer, or over an [`ExplicitBase`]
//!   the base's layer, the image's own layer and the image of metadata; and the writable disk's
//!   tree and `mkfs.ext4` recipe.
//! - [`RemoteImage`] encodes an image as a layer object (LSMT, stored as a ZFile, wrapped in
//!   tar), its disk chain document and its manifest, into a directory of complete objects.
//! - [`WholeDisk`] checks the partition table of a Windows or macOS guest's disk before it is
//!   encoded.
//! - [`Ext4Reader`] reads an ext4 disk in user space, with no mount; [`SandboxLayer`] encodes
//!   what a sandbox wrote over its overlay root as the next version's layer stream.
//! - [`NextVersion`] builds the read-only images of a template's next version from a sandbox's
//!   change: the version's layers kept, the change's layer (or the top layer folded with it) and
//!   an image of metadata over them; [`build_disk_from_stream`] its writable disk.
//! - [`ToolkitImage`] filters a toolkit's source into one tar stream ([`filter_toolkit`]) and
//!   builds it as a read-only EROFS image whose bytes the build operation names.

#![forbid(unsafe_code)]

mod apply;
mod base;
mod content;
pub mod erofs;
mod error;
mod ext4;
mod ext4read;
mod gpt;
mod hosts;
mod mounted;
mod overlay;
mod pax;
mod recipe;
mod remote;
mod sandbox;
#[cfg(test)]
#[path = "testkit.test.rs"]
mod testkit;
mod toolkit;
mod tree;
mod upper;
mod version;

pub use apply::{
    DigestReader, LayerCompression, LayerStats, OPAQUE_MARKER, OVERLAY_OPAQUE,
    OVERLAY_XATTR_PREFIX, WHITEOUT_PREFIX, apply_layer, apply_overlay_layer, representable_xattr,
};
pub use base::{ExplicitBase, diff_from_base};
pub use content::{Content, ContentStore};
pub use error::{BuildError, Result};
pub use ext4::{EXT4_ACCEPTED_INCOMPAT, Ext4Superblock};
pub use ext4read::{Ext4DirEntry, Ext4Inode, Ext4Reader, Extent as Ext4Extent, ROOT_INO};
pub use gpt::WholeDisk;
pub use hosts::{HostsSource, LOOPBACK_NAMES, ensure_loopback_names, names_localhost};
pub use mounted::MountedVersion;
pub use overlay::{
    DirectSubtree, LayerImage, OverlayBuild, OverlayOutput, OverlayRoot, prepare_direct,
};
pub use recipe::{ImageRole, LABEL_NOINLINE, PRODUCER, Recipe};
pub use remote::{
    DISK_CHAIN_MEDIA_TYPE, EncodeOptions, EncodedImage, LAYER_MEDIA_TYPE, ObjectCompression,
    RemoteImage, StoredObject,
};
pub use sandbox::{SandboxLayer, SandboxLayerBounds, SandboxLayerStats};
pub use toolkit::{
    FilterStats, TOOLKIT_ENTRIES, TOOLKIT_IMAGE_BYTES, TOOLKIT_SOURCE_BYTES, ToolkitBounds,
    ToolkitBuilt, ToolkitImage, ToolkitOwner, filter_toolkit,
};
pub use tree::{
    FileData, MAX_NAME_BYTES, MAX_NODES, MAX_PATH_BYTES, MAX_SYMLINK_FOLLOWS, Metadata, Node,
    NodeId, NodeKind, Place, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK, S_IFMT, S_IFREG,
    S_IFSOCK, StagingTree, join_path, split_path,
};
pub use upper::{
    UPPER_TREE_DIRS, UpperDisk, build_disk_from_stream, check_stream_builder, mkfs_ext4_command,
    read_ext4_superblock,
};
pub use version::{MAX_LAYERS, NextImages, NextLayer, NextVersion};
