// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A drive that offers its guest no flush.
//!
//! A guest that is offered one sends it after each synced write, and waits for
//! it. Where the manager's policy is that nothing on the host outlives a loss
//! of its power, the flush protects nothing: a write that completed is in the
//! host's page cache or in its file, and stays there when the guest or this
//! process ends. The guest's own syncs still write its dirty pages and wait
//! for them.
//!
//! The offer is what makes the difference, and not the guest's answer. A drive
//! that offers no flush completes each write as it is. A guest that was
//! offered one and did not take it has each write synced, as the protocol
//! says. A restored guest keeps what it was offered: the snapshot has it.

use virtio_bindings::virtio_blk::{VIRTIO_BLK_F_CONFIG_WCE, VIRTIO_BLK_F_FLUSH};

use super::Block;

const FLUSH: u64 = 1 << VIRTIO_BLK_F_FLUSH;
const CONFIG_WCE: u64 = 1 << VIRTIO_BLK_F_CONFIG_WCE;

impl Block {
    /// Takes the flush, and the switch of the cache's mode that stands on it,
    /// off the offer of a drive that no guest has seen yet.
    pub fn offer_no_flush(&mut self) {
        self.common.avail_features &= !(FLUSH | CONFIG_WCE);
    }

    /// Whether the drive offers a flush.
    pub(super) fn offers_flush(&self) -> bool {
        self.common.avail_features & FLUSH != 0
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
    use virtio_bindings::virtio_config::VIRTIO_F_VERSION_1;
    use vmm_sys_util::eventfd::EventFd;
    use vmm_sys_util::tempdir::TempDir;

    use super::super::BlockState;
    use super::*;
    use crate::VirtioDevice;

    fn make_block(dir: &Path, state: Option<BlockState>) -> Block {
        let path = dir.join("flush.raw");
        fs::write(&path, vec![0u8; 1 << 20]).unwrap();
        let options = DiskOpenOptions {
            path: &path,
            readonly: false,
            direct: false,
            sparse: true,
            backing_files: false,
            disable_io_uring: true,
            disable_aio: true,
        };
        Block::new(
            "flush".to_string(),
            open_disk(&options, ImageType::Raw).unwrap(),
            path,
            false,
            false,
            1,
            128,
            None,
            SeccompAction::Allow,
            None,
            EventFd::new(0).unwrap(),
            state,
            BTreeMap::new(),
            true,
            LockGranularityChoice::default(),
            None,
        )
        .unwrap()
    }

    #[test]
    fn a_drive_that_offers_no_flush_completes_a_write_as_it_is() {
        let dir = TempDir::new_with_prefix("/dev/shm/ch-flush").unwrap();
        let mut block = make_block(dir.as_path(), None);
        block.offer_no_flush();
        assert_eq!(block.features() & (FLUSH | CONFIG_WCE), 0);
        // The guest takes all that is offered, and whatever it writes into the
        // field of the mode changes nothing.
        block.ack_features(block.features());
        assert!(block.is_writeback_enabled(true));
        assert!(block.is_writeback_enabled(false));

        // The guest of a snapshot keeps the offer, and its writes complete the
        // same way.
        let restored = make_block(dir.as_path(), Some(block.state()));
        assert_eq!(restored.features() & (FLUSH | CONFIG_WCE), 0);
        assert!(restored.is_writeback_enabled(true));
    }

    #[test]
    fn a_guest_that_was_offered_a_flush_has_what_the_protocol_says() {
        let dir = TempDir::new_with_prefix("/dev/shm/ch-flush").unwrap();
        let mut block = make_block(dir.as_path(), None);
        assert_ne!(block.features() & FLUSH, 0, "a drive offers it by itself");
        // One that does not take it has its writes synced.
        block.ack_features(1 << VIRTIO_F_VERSION_1);
        assert!(!block.is_writeback_enabled(true));
        // One that takes it flushes by itself, also after a restore.
        block.ack_features(FLUSH);
        assert!(block.is_writeback_enabled(true));
        let restored = make_block(dir.as_path(), Some(block.state()));
        assert_ne!(restored.features() & FLUSH, 0);
        assert!(restored.is_writeback_enabled(true));
    }
}
