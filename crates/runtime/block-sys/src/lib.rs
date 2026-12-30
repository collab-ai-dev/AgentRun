//! Safe bindings of the kernel calls a node's disks need, read-only towards devices.
//!
//! - [`BlockIdentity`] and [`DeviceSize`]: what a read-only block device is (its device number,
//!   its read-only flag, its size and its disk sequence), so that a writer stands only on the
//!   exact device incarnation a descriptor names.
//! - [`DataExtents`]: the data runs of a file, found with `SEEK_DATA` and `SEEK_HOLE`.
//! - [`FileMapping`]: the extents of a file (`FS_IOC_FIEMAP`), which tell a written extent from
//!   an allocated one that was never written.
//! - [`begin_write_back`]: the start of a file's write-back, which waits for nothing.
//! - [`write_back`]: a file's write-back to its end, so that the kernel can take its pages back.
//! - [`ExtentCopy`]: the copy of a file by its data extents through a buffer, never by sharing
//!   extents.
//!
//! The ioctls are Linux-only. Elsewhere a device call refuses with
//! [`BlockError::Unsupported`], and a file call falls back to what the platform offers (the data
//! extents where `SEEK_DATA` works, else the whole file as one data extent), so the logic above
//! these calls runs and is tested on every platform.

#![deny(unsafe_code)]

mod copy;
mod device;
mod error;
mod extents;
mod mapping;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod write_back;

pub use copy::{CopyReport, ExtentCopy};
pub use device::{BlockIdentity, DeviceSize, ExpectedDevice};
pub use error::{BlockError, Result};
pub use extents::DataExtents;
pub use mapping::{Extent, FileMapping};
pub use write_back::{begin_write_back, write_back};
