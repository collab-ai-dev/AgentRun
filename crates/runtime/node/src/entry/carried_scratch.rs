//! The scratch disks a checkpoint dropped, as the checkpoint itself names them.
//!
//! A scratch disk's data stays behind, but its place does not: the guest has it unmounted, and
//! each restore lays the disk fresh over its base and mounts it again. A restore on this node
//! reads the disks from the checkpoint's record. One on another node has the files alone, whose
//! VM description says that a drive is a scratch disk and not where the guest mounts it. So the
//! seal writes the declarations beside the files, and they are published with them.

use std::path::Path;

use agentrun_mounts::{Declaration, SourceKind};

use crate::error::{EngineError, Result};

/// The file of a checkpoint's directory that names the scratch disks its capture dropped.
pub(crate) const SCRATCH_DISKS: &str = "scratch.json";

/// Names `disks` in the checkpoint `directory`, before its files are listed.
pub(crate) fn write(directory: &Path, disks: &[Declaration]) -> Result<()> {
    let bytes = serde_json::to_vec(disks).map_err(|error| EngineError::Record {
        what: "a checkpoint's scratch disks",
        error,
        location: snafu::location!(),
    })?;
    let path = directory.join(SCRATCH_DISKS);
    std::fs::write(&path, bytes).map_err(|error| EngineError::Io {
        what: "name a checkpoint's scratch disks",
        path,
        error,
        location: snafu::location!(),
    })
}

/// The scratch disks the capture of the checkpoint `directory` dropped; none where it names
/// none. A list that does not read, or names another kind of mount, is refused: a guest that
/// was never told of its disk would write into the place it is parked on.
pub(crate) fn read(directory: &Path) -> Result<Option<Vec<Declaration>>> {
    let path = directory.join(SCRATCH_DISKS);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(EngineError::Io {
                what: "read a checkpoint's scratch disks",
                path,
                error,
                location: snafu::location!(),
            });
        }
    };
    let disks: Vec<Declaration> =
        serde_json::from_slice(&bytes).map_err(|error| EngineError::ArtifactUnavailable {
            what: format!(
                "the scratch disks named in {} do not read: {error}",
                path.display()
            ),
            location: snafu::location!(),
        })?;
    if (disks.iter()).any(|disk| disk.kind() != SourceKind::Ephemeral) {
        return Err(EngineError::ArtifactUnavailable {
            what: format!("{} names a mount that is no scratch disk", path.display()),
            location: snafu::location!(),
        });
    }
    Ok((!disks.is_empty()).then_some(disks))
}

#[cfg(test)]
#[path = "carried_scratch.test.rs"]
mod tests;
