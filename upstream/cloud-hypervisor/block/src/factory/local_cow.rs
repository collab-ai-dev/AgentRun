// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! Opens a `LocalCow` drive: the local COW engine opens the delta by its
//! path itself, so the factory opens no file for it. A build without the
//! engine refuses the drive.

use super::DiskOpenOptions;
use crate::disk_file::AsyncFullDiskFile;
use crate::error::BlockResult;

#[cfg(feature = "local-cow")]
pub(super) fn open(options: &DiskOpenOptions<'_>) -> BlockResult<Box<dyn AsyncFullDiskFile>> {
    use crate::formats::local_cow::LocalCowDisk;

    Ok(Box::new(LocalCowDisk::open(options)?))
}

#[cfg(not(feature = "local-cow"))]
pub(super) fn open(options: &DiskOpenOptions<'_>) -> BlockResult<Box<dyn AsyncFullDiskFile>> {
    use std::io;

    use crate::error::{BlockError, BlockErrorKind};

    Err(BlockError::new(
        BlockErrorKind::UnsupportedFeature,
        io::Error::new(
            io::ErrorKind::Unsupported,
            "this build has no local COW engine (feature local-cow)",
        ),
    )
    .with_path(options.path))
}
