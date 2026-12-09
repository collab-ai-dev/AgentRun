#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn the_scratch_root_maps_extents() {
    let root = extent_scratch_root().unwrap();
    FileMapping::check_dir(&root).unwrap();
    // A scratch directory made there maps them too.
    let dir = tempfile::tempdir_in(&root).unwrap();
    FileMapping::check_dir(dir.path()).unwrap();
}
