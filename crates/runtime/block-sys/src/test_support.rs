//! What the tests of this crate and of the crates above it share (feature `test-support`).

use std::path::PathBuf;

use crate::FileMapping;

/// The directory a test makes its scratch directories in when their files must map their extents
/// (a writer that allocates ahead, a local assembly and the cut of a root drive read a payload's
/// written allocation by them): the first of the temporary directory, `/var/tmp` and the running
/// binary's own directory where [`FileMapping::check_dir`] answers. tmpfs, a common temporary
/// directory, refuses `FS_IOC_FIEMAP`. Where none answers, each refusal: what needs the extents
/// cannot run there either.
pub fn extent_scratch_root() -> std::result::Result<PathBuf, String> {
    let mut candidates = vec![std::env::temp_dir(), PathBuf::from("/var/tmp")];
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
    {
        candidates.push(dir);
    }
    let mut refusals = Vec::new();
    for candidate in candidates {
        match FileMapping::check_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) => refusals.push(format!("{}: {error:?}", candidate.display())),
        }
    }
    Err(format!(
        "no scratch directory here maps extents: {}",
        refusals.join("; ")
    ))
}

#[cfg(test)]
#[path = "test_support.test.rs"]
mod tests;
