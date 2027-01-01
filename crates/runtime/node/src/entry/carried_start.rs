//! What a checkpoint's guest was started with, as the checkpoint itself names it.
//!
//! A restore of the memory starts nothing: the application runs in it and the agent holds the
//! hooks. A later pause of that sandbox's disks alone drops the memory, and the boot over them has
//! to start both again. The restored sandbox may lie on another node than the captured one, which
//! has the checkpoint's files alone. So the seal writes the application and the hooks beside the
//! files, and they are published with them. The sandbox's environment stays out: the memory holds
//! it, and a pause of the disks asks the guest for it.

use std::path::Path;

use agentrun_node_store::SandboxRecord;

use crate::entry::disk_pause::BootRecord;
use crate::error::{EngineError, Result};

/// The file of a checkpoint's directory that names what its guest was started with.
pub(crate) const GUEST_START: &str = "start.json";

/// Names the application and the hooks of the captured `record` in the checkpoint `directory`,
/// before its files are listed; nothing where its guest was started with neither.
pub(crate) fn write(directory: &Path, record: &SandboxRecord) -> Result<()> {
    let Some(start) = BootRecord::of(record)?
        .map(|boot| BootRecord {
            environment: None,
            ..boot
        })
        .filter(|boot| boot.application.is_some() || boot.hooks.is_some())
    else {
        return Ok(());
    };
    let bytes = serde_json::to_vec(&start).map_err(|error| EngineError::Record {
        what: "what a checkpoint's guest was started with",
        error,
        location: snafu::location!(),
    })?;
    let path = directory.join(GUEST_START);
    std::fs::write(&path, bytes).map_err(|error| EngineError::Io {
        what: "name what a checkpoint's guest was started with",
        path,
        error,
        location: snafu::location!(),
    })
}

/// What the guest of the checkpoint `directory` was started with; none where it names nothing.
/// A file that does not read is refused: the sandbox would lose its application at a later boot.
pub(crate) fn read(directory: &Path) -> Result<Option<BootRecord>> {
    let path = directory.join(GUEST_START);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(EngineError::Io {
                what: "read what a checkpoint's guest was started with",
                path,
                error,
                location: snafu::location!(),
            });
        }
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| EngineError::ArtifactUnavailable {
            what: format!("{} does not read: {error}", path.display()),
            location: snafu::location!(),
        })
}

#[cfg(test)]
#[path = "carried_start.test.rs"]
mod tests;
