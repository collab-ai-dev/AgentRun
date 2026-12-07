//! Where a running guest's memory came from, as the row's `memory` section records it, and the
//! checkpoint the record of its written pages starts at.
//!
//! A start writes the section whole: a boot (`boot`), a restore of a checkpoint (`checkpoint`,
//! naming it) or a take of warm stock (`warm`). A capture after which the guest runs on starts
//! the VMM's record of the written pages again: the `snapshotting` commit names the capture in
//! flight (`capturing`), and the seal that records its checkpoint names it as `captured`. A
//! capture that never sealed leaves `capturing`: whether its VMM cleared its record is not known.
//!
//! A running handoff's first round lies over the memory [`MemoryStart::written_over`] answers:
//! none for a booted guest (a seed), a checkpoint's memory chain otherwise.

use agentrun_identity::ArtifactId;
use agentrun_node_store::{SandboxRecord, Section};
use serde::{Deserialize, Serialize};

use crate::error::{EngineError, Result};

/// How the guest's memory started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MemoryFrom {
    /// A boot: every page it holds it wrote since.
    Boot,
    /// A restore of a checkpoint.
    Checkpoint,
    /// A take of warm stock.
    Warm,
}

/// The row's `memory` section.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MemoryStart {
    /// How the memory started.
    pub from: MemoryFrom,
    /// The checkpoint a restore started from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<ArtifactId>,
    /// The checkpoint of the last sealed capture after which the guest ran on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured: Option<ArtifactId>,
    /// The checkpoint of a capture in flight, or one that never sealed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capturing: Option<ArtifactId>,
}

/// What a guest's written pages lie over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WrittenOver {
    /// No page: the guest booted, and holds only what it wrote.
    Nothing,
    /// The memory of a checkpoint.
    Checkpoint(ArtifactId),
}

impl MemoryStart {
    /// A boot.
    pub(crate) fn boot() -> Self {
        MemoryStart {
            from: MemoryFrom::Boot,
            checkpoint: None,
            captured: None,
            capturing: None,
        }
    }

    /// A restore of `checkpoint`.
    pub(crate) fn restored(checkpoint: ArtifactId) -> Self {
        MemoryStart {
            checkpoint: Some(checkpoint),
            from: MemoryFrom::Checkpoint,
            ..MemoryStart::boot()
        }
    }

    /// A take of warm stock.
    pub(crate) fn warm() -> Self {
        MemoryStart {
            from: MemoryFrom::Warm,
            ..MemoryStart::boot()
        }
    }

    /// The section `record` holds; none where it holds none, or one this node cannot read.
    pub(crate) fn of(record: &SandboxRecord) -> Option<Self> {
        let section = record.memory.as_ref()?;
        serde_json::from_value(section.value().clone()).ok()
    }

    /// Writes the section into `record`.
    pub(crate) fn write(&self, record: &mut SandboxRecord) -> Result<()> {
        let value = serde_json::to_value(self).map_err(|error| {
            EngineError::invalid(format!("the memory section does not encode: {error}"))
        })?;
        record.memory = Section::new(value);
        Ok(())
    }

    /// What the guest's written pages lie over: none where it is not known.
    pub(crate) fn written_over(&self) -> Option<WrittenOver> {
        if self.capturing.is_some() {
            return None;
        }
        if let Some(captured) = self.captured {
            return Some(WrittenOver::Checkpoint(captured));
        }
        match self.from {
            MemoryFrom::Boot => Some(WrittenOver::Nothing),
            MemoryFrom::Checkpoint => self.checkpoint.map(WrittenOver::Checkpoint),
            MemoryFrom::Warm => None,
        }
    }
}

/// Names the capture of `artifact` in flight in `record`'s section, where it has one.
pub(crate) fn capturing(record: &mut SandboxRecord, artifact: ArtifactId) -> Result<()> {
    let Some(mut start) = MemoryStart::of(record) else {
        return Ok(());
    };
    start.capturing = Some(artifact);
    start.write(record)
}

/// The capture of `artifact` sealed: the written pages lie over its checkpoint from now on.
pub(crate) fn captured(record: &mut SandboxRecord, artifact: ArtifactId) -> Result<()> {
    let Some(mut start) = MemoryStart::of(record) else {
        return Ok(());
    };
    if start.capturing == Some(artifact) {
        start.capturing = None;
        start.captured = Some(artifact);
    }
    start.write(record)
}

#[cfg(test)]
#[path = "memory_start.test.rs"]
mod tests;
