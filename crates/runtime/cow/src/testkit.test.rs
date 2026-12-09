//! Helpers the unit tests share.

#![allow(clippy::unwrap_used, clippy::expect_used)]

/// A scratch directory on a filesystem that maps a file's extents.
pub(crate) fn extent_dir() -> tempfile::TempDir {
    tempfile::tempdir_in(agentrun_block_sys::test_support::extent_scratch_root().unwrap()).unwrap()
}
