//! The backend-neutral description of a VM: its shape and size, its devices and their layout,
//! its drives, filesystems and NICs; the capability matrix as data; the jail shape a VMM is
//! spawned into; the restore format key; the owner manifest and the signed claim that proves
//! which run owns a VMM process. No I/O: the control process and the drivers do the reading and
//! writing.

#![forbid(unsafe_code)]

mod capability;
mod error;
mod jail_shape;
mod layout;
mod manifest;
mod nic;
mod owner;
mod path;
mod restore;
mod spec;
mod vsock;

pub use capability::{
    Adoption, Backend, CapabilityMatrix, CpuBaseline, Feature, GuestBlockSizes, HostProofs,
    IoEngine, NetworkForm, RestoreMode, Support, ToolsDrivePolicy, VirtioTransport,
};
pub use error::{Result, VmmIrError};
pub use jail_shape::{JailNetwork, JailShape};
pub use layout::{DeviceLayout, DriveRole, DriveSlot, PmemRole, PmemSlot};
pub use manifest::{MemoryState, OWNER_MANIFEST_FILE, OwnerManifest, WrittenPages};
pub use nic::{NicAddress, NicLink};
pub use owner::{OWNER_CLAIM_VERSION, OwnerClaim, OwnerKey};
pub use path::{HostPath, MAX_HOST_PATH_BYTES};
pub use restore::{KvmAbiClass, MAX_LAYOUT_TAG_BYTES, RestoreFormatKey, StateFormat};
pub use spec::{
    BlockSize, DataDisk, DiskAtime, EnvdRelease, FsAttachment, GuestArch, GuestBoot, GuestOs,
    GuestRuntime, ImageFile, MAX_FS_QUEUE_SIZE, MAX_FS_TAG_BYTES, MAX_NIC_QUEUE_PAIRS, MAX_NICS,
    MAX_OVERLAY_IMAGES, MacAddress, Nic, OverlayStack, OverlayTransport, Root, RootBacking,
    RootLayout, TOOLS_DRIVE_ALIGN_BYTES, ToolsDrive, VmDescription, VmSpec,
};
pub use vsock::{VSOCK_CONNECTIONS, VSOCK_NODE_CONNECTIONS, VSOCK_SESSIONS};

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
