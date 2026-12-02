// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! What a `LocalCow` disk refuses: the local COW engine serves a writable
//! delta in the VMM, opens its parents by name, chooses direct I/O from the
//! delta's header and runs each queue on a ring of at most 128 entries.

use block::ImageType;

use super::{ValidationError, ValidationResult};
use crate::vm_config::DiskConfig;

/// The deepest queue of a `LocalCow` disk: one ring entry a request.
const MAX_QUEUE_SIZE: u16 = 128;
/// The most queues of a `LocalCow` disk: an image serves at most 31
/// engines, the drive's own among them.
const MAX_QUEUES: u16 = 30;

/// Refuses a `LocalCow` disk the engine cannot serve; any other disk passes.
pub(super) fn validate(disk: &DiskConfig) -> ValidationResult<()> {
    if disk.image_type != ImageType::LocalCow {
        return Ok(());
    }
    let refusal = if !cfg!(feature = "local-cow") {
        Some("this build has no local COW engine")
    } else if disk.vhost_user {
        Some("the engine runs in the VMM, not behind vhost-user")
    } else if disk.readonly {
        Some("a delta drive is writable")
    } else if disk.direct {
        Some("the delta's header chooses direct I/O")
    } else if disk.disable_io_uring {
        Some("the engine runs on io_uring")
    } else if !disk.backing_files {
        Some("a delta reads its parents: backing_files is required")
    } else if disk.queue_size > MAX_QUEUE_SIZE {
        Some("a queue is at most 128 deep")
    } else if disk.num_queues > MAX_QUEUES {
        Some("a drive has at most 30 queues")
    } else {
        None
    };
    match refusal {
        Some(why) => Err(ValidationError::InvalidLocalCowDisk(why)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// The disk a manager describes for a writable drive.
    const NODE_DISK: &str = r#"{"id": "rootfs", "path": "/run/vm/drive-0", "readonly": false,
        "direct": false, "num_queues": 4, "queue_size": 128, "image_type": "LocalCow",
        "backing_files": true, "guest_block_size": 4096, "guest_optimal_io_size": 524288}"#;

    fn node_disk() -> DiskConfig {
        serde_json::from_str(NODE_DISK).unwrap()
    }

    #[test]
    fn the_disk_a_manager_describes_parses() {
        let disk = node_disk();
        assert_eq!(disk.image_type, ImageType::LocalCow);
        assert_eq!(disk.path, Some(PathBuf::from("/run/vm/drive-0")));
        assert_eq!(disk.guest_block_size, Some(4096));
        assert_eq!(disk.guest_optimal_io_size, Some(524_288));
        assert!(disk.backing_files && disk.sparse && !disk.direct);
        assert_eq!(
            validate(&disk).is_ok(),
            cfg!(feature = "local-cow"),
            "a build validates the disk exactly when it has the engine"
        );
    }

    #[cfg(feature = "local-cow")]
    #[test]
    fn what_the_engine_cannot_serve_is_refused() {
        let refusals: [fn(&mut DiskConfig); 7] = [
            |d| d.vhost_user = true,
            |d| d.readonly = true,
            |d| d.direct = true,
            |d| d.disable_io_uring = true,
            |d| d.backing_files = false,
            |d| d.queue_size = 256,
            |d| d.num_queues = 31,
        ];
        for refuse in refusals {
            let mut disk = node_disk();
            refuse(&mut disk);
            assert!(matches!(
                validate(&disk),
                Err(ValidationError::InvalidLocalCowDisk(_))
            ));
        }
    }

    #[test]
    fn another_image_type_is_not_looked_at() {
        let mut disk = node_disk();
        disk.image_type = ImageType::Raw;
        disk.readonly = true;
        disk.direct = true;
        validate(&disk).unwrap();
    }
}
