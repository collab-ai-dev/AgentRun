//! Helpers the unit tests share.

#![allow(clippy::unwrap_used, clippy::expect_used)]

/// A scratch directory on a filesystem that maps a file's extents: on Linux the engine reads a
/// payload's written allocation by them. The first of the temporary directory, `/var/tmp` and the
/// test binary's own directory where `FileMapping::check_dir` answers (tmpfs, a common `TMPDIR`,
/// refuses `FS_IOC_FIEMAP`). Where none does, the test fails, naming each refusal, since the
/// engine cannot run there either.
pub(crate) fn extent_dir() -> tempfile::TempDir {
    let mut candidates = vec![std::env::temp_dir(), std::path::PathBuf::from("/var/tmp")];
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
    {
        candidates.push(dir);
    }
    let mut refusals = Vec::new();
    for candidate in candidates {
        match agentrun_block_sys::FileMapping::check_dir(&candidate) {
            Ok(()) => return tempfile::tempdir_in(&candidate).unwrap(),
            Err(error) => refusals.push(format!("{}: {error}", candidate.display())),
        }
    }
    panic!(
        "no scratch directory here maps extents: {}",
        refusals.join("; ")
    );
}
