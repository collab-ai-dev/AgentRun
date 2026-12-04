// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! What a drive tells the guest of the requests it takes.
//!
//! A discard or a write-zeroes request covers at most 128 MiB, so that one
//! request, a whole-disk trim among them, never holds its queue's thread for
//! long: the guest splits a larger range into requests of this size.
//!
//! A manager may set the optimal I/O size the drive reports in place of what
//! its image reports. A guest kernel takes it for the read-ahead of the disk,
//! and a file-backed image reports none, so a manager that wants a smaller
//! read-ahead than the guest's default reports half of it.

use super::{Block, SECTOR_SIZE};

/// The most sectors one discard or write-zeroes request covers: 128 MiB.
pub(super) const MAX_ZERO_SECTORS: u32 = 262_144;

impl Block {
    /// Reports `bytes` as the drive's optimal I/O size, in logical blocks
    /// rounded down; a size below one logical block reports none.
    pub fn set_guest_optimal_io_size(&mut self, bytes: u64) {
        let block = u64::from(self.config.blk_size).max(SECTOR_SIZE);
        self.config.opt_io_size = u32::try_from(bytes / block).unwrap_or(u32::MAX);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;

    use block::ImageType;
    use block::factory::{DiskOpenOptions, open_disk};
    use block::fcntl::LockGranularityChoice;
    use seccompiler::SeccompAction;
    use vmm_sys_util::eventfd::EventFd;
    use vmm_sys_util::tempdir::TempDir;

    use super::*;

    fn make_block(dir: &Path, guest_block_size: Option<u32>) -> Block {
        let path = dir.join("limits.raw");
        fs::write(&path, vec![0u8; 1 << 20]).unwrap();
        let disk = open_disk(
            &DiskOpenOptions {
                path: &path,
                readonly: false,
                direct: false,
                sparse: true,
                backing_files: false,
                disable_io_uring: true,
                disable_aio: true,
            },
            ImageType::Raw,
        )
        .unwrap();
        Block::new(
            "limits".to_string(),
            disk,
            path,
            false,
            false,
            1,
            128,
            None,
            SeccompAction::Allow,
            None,
            EventFd::new(0).unwrap(),
            None,
            BTreeMap::new(),
            true,
            LockGranularityChoice::default(),
            guest_block_size,
        )
        .unwrap()
    }

    #[test]
    fn discard_and_write_zeroes_cover_at_most_128_mib() {
        let dir = TempDir::new_with_prefix("/dev/shm/ch-limits").unwrap();
        let block = make_block(dir.as_path(), None);
        let (discard, zeroes) = (
            block.config.max_discard_sectors,
            block.config.max_write_zeroes_sectors,
        );
        if block.disk_image.supports_sparse_operations() {
            assert_eq!(u64::from(discard) * SECTOR_SIZE, 128 << 20);
            assert_eq!(u64::from(zeroes) * SECTOR_SIZE, 128 << 20);
        } else {
            assert_eq!((discard, zeroes), (0, 0));
        }
    }

    #[test]
    fn the_optimal_io_size_is_counted_in_logical_blocks() {
        let dir = TempDir::new_with_prefix("/dev/shm/ch-limits").unwrap();
        let mut block = make_block(dir.as_path(), Some(4096));
        let reported = block.config.opt_io_size;
        assert_eq!(reported, 0, "a file reports no optimal I/O size");
        block.set_guest_optimal_io_size(512 << 10);
        let reported = block.config.opt_io_size;
        assert_eq!(reported, 128);
        block.set_guest_optimal_io_size(4095);
        let reported = block.config.opt_io_size;
        assert_eq!(reported, 0);

        let mut block = make_block(dir.as_path(), None);
        block.set_guest_optimal_io_size(512 << 10);
        let reported = block.config.opt_io_size;
        assert_eq!(reported, 1024);
    }
}
