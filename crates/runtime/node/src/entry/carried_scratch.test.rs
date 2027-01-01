#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{SCRATCH_DISKS, read, write};
use crate::error::EngineError;
use crate::testing::{live_mount, scratch_disk};

#[test]
fn a_checkpoint_names_the_disks_it_dropped_and_no_other_mount() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(read(dir.path()).unwrap(), None);
    let disks = vec![scratch_disk("cache"), scratch_disk("tmp")];
    write(dir.path(), &disks).unwrap();
    assert_eq!(read(dir.path()).unwrap(), Some(disks));
    write(dir.path(), &[]).unwrap();
    assert_eq!(read(dir.path()).unwrap(), None);
    // Neither a mount that is no disk of the checkpoint nor a torn list goes for "none".
    write(dir.path(), &[live_mount("data", "/data", "bucket")]).unwrap();
    let refused = read(dir.path()).unwrap_err();
    assert!(matches!(refused, EngineError::ArtifactUnavailable { .. }));
    std::fs::write(dir.path().join(SCRATCH_DISKS), b"[{").unwrap();
    let refused = read(dir.path()).unwrap_err();
    assert!(matches!(refused, EngineError::ArtifactUnavailable { .. }));
}
