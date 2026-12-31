//! Copies across disks: a hard link does not cross a filesystem, so where a pin or a capture
//! keeps a base that a store of another disk holds, the node copies it by its data extents.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use agentrun_block_sys::{CopyReport, ExtentCopy};
use snafu::ResultExt;

use crate::error::{CopySnafu, IoSnafu, LinkLimitSnafu, RefusedSnafu, Result, is_errno};
use crate::metrics::METRICS;

/// How a file reached its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkOutcome {
    /// A hard link.
    Linked,
    /// The target was there: the same file, or an earlier copy on another device.
    Existing,
    /// A copy of the data extents, counted.
    Copied(CopyReport),
}

/// Keeps `from` at `to`: a hard link, or across filesystems (`EXDEV`) a copy of its data
/// extents to a staged name beside the target, renamed onto it. Each copy is counted.
pub fn link_or_copy(from: &Path, to: &Path) -> Result<LinkOutcome> {
    link_or_copy_with(from, to, |from, to| fs::hard_link(from, to))
}

/// [`link_or_copy`] with the link call given, so a test can answer `EXDEV`.
pub(crate) fn link_or_copy_with(
    from: &Path,
    to: &Path,
    link: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<LinkOutcome> {
    let error = match link(from, to) {
        Ok(()) => return Ok(LinkOutcome::Linked),
        Err(error) => error,
    };
    if error.kind() == io::ErrorKind::AlreadyExists {
        let source = fs::metadata(from).context(IoSnafu {
            op: "stat",
            path: from,
        })?;
        let target = fs::metadata(to).context(IoSnafu {
            op: "stat",
            path: to,
        })?;
        // The same file, or on another device than the source: an earlier copy stands.
        if target.dev() != source.dev() || target.ino() == source.ino() {
            return Ok(LinkOutcome::Existing);
        }
        return RefusedSnafu {
            reason: "another file of the source's filesystem holds the target's name",
        }
        .fail();
    }
    if is_errno(&error, rustix::io::Errno::MLINK) {
        return LinkLimitSnafu { path: from }.fail();
    }
    if !is_errno(&error, rustix::io::Errno::XDEV) {
        return Err(error).context(IoSnafu {
            op: "link",
            path: to,
        });
    }
    let report = copy_apart(from, to)?;
    METRICS.base_copied();
    Ok(LinkOutcome::Copied(report))
}

/// Copies the data extents of `from` to a staged name beside `to`, renamed onto it: a file of its
/// own, whichever filesystem `to` is on.
pub fn copy_apart(from: &Path, to: &Path) -> Result<CopyReport> {
    ExtentCopy::new().copy_to(from, to).context(CopySnafu)
}

/// Hard-links `from` as `to`; the same file there already stands. Answers false where `to` is on
/// another filesystem, and copies nothing.
pub fn link_within(from: &Path, to: &Path) -> Result<bool> {
    let mut apart = false;
    let linked = link_or_copy_with(from, to, |from, to| {
        let linked = fs::hard_link(from, to);
        if linked
            .as_ref()
            .is_err_and(|error| is_errno(error, rustix::io::Errno::XDEV))
        {
            apart = true;
            return Ok(());
        }
        linked
    });
    linked.map(|_| !apart)
}

#[cfg(test)]
#[path = "copy.test.rs"]
mod tests;
