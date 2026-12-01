//! The owner manifest: what a VMM's run directory says about the VM it runs, read by a
//! restarted control process to adopt it.
//!
//! The control process writes it after the process holds its slot, its leaf's limits are set,
//! its start ticks are read and its disks and memory are laid out, and before the VM is
//! configured or started. A resize writes the size reached into its `spec`; a capture moves its
//! memory's `top`. Every object refuses an unknown field.

use agentrun_identity::BackendId;
use serde::{Deserialize, Serialize};

use crate::capability::IoEngine;
use crate::error::{Result, invalid};
use crate::owner::OwnerClaim;
use crate::path::HostPath;
use crate::spec::{FsAttachment, VmDescription};

/// The file name of an owner manifest in a run directory.
pub const OWNER_MANIFEST_FILE: &str = "owner.json";

/// How the next capture learns the pages the guest wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WrittenPages {
    /// KVM's dirty log.
    DirtyLog,
    /// The VMM's pagemap.
    Pagemap,
}

/// Where the guest's memory stands.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MemoryState {
    /// A booted guest: its memory is anonymous until a capture writes a full image (`base`) or
    /// seals a layer (`top`).
    Booted {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<HostPath>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        top: Option<HostPath>,
    },
    /// A guest restored over layers: the base file, the newest sealed layer, and the memory
    /// devices it maps.
    Layered {
        base: HostPath,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        top: Option<HostPath>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        devices: Vec<HostPath>,
    },
    /// A guest whose memory a pager serves. (A struct variant, so that a field beside its kind
    /// is refused.)
    Paged {},
}

impl MemoryState {
    /// A fresh boot's memory.
    pub const BOOTED: MemoryState = MemoryState::Booted {
        base: None,
        top: None,
    };
}

/// An owner manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerManifest {
    /// The backend's own manifest schema.
    pub version: u32,
    pub backend_id: BackendId,
    pub pid: u32,
    /// The process's start time in clock ticks, from its `stat`.
    pub process_start_ticks: u64,
    /// The signed owner claim.
    pub owner_lease: OwnerClaim,
    /// The template reference the VM booted from.
    pub template: String,
    pub network_adapter_profile_version: u32,
    /// Firecracker only: the block engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub io_engine: Option<IoEngine>,
    /// Firecracker only: dirty-page tracking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_dirty_pages: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written_pages: Option<WrittenPages>,
    /// The VM, at its current size.
    pub spec: VmDescription,
    /// The network namespace the VMM runs in.
    pub netns_path: HostPath,
    /// Firecracker only: the TAP queue descriptors the VMM was lent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tap_queue_fds: Vec<i32>,
    pub memory: MemoryState,
    /// Cloud Hypervisor only: the filesystems attached.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attached_fs: Vec<FsAttachment>,
}

impl OwnerManifest {
    /// Decodes a manifest's JSON and checks it.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let manifest: OwnerManifest = match serde_json::from_slice(bytes) {
            Ok(manifest) => manifest,
            Err(error) => return invalid("an owner manifest", error.to_string()),
        };
        manifest.check()?;
        Ok(manifest)
    }

    /// The manifest's JSON.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.check()?;
        match serde_json::to_vec(self) {
            Ok(bytes) => Ok(bytes),
            Err(error) => invalid("an owner manifest", error.to_string()),
        }
    }

    /// Checks the fields that depend on one another.
    pub fn check(&self) -> Result<()> {
        if self.pid == 0 {
            return invalid("an owner manifest", "pid 0");
        }
        if self.template.is_empty() {
            return invalid("an owner manifest", "no template reference");
        }
        if self.network_adapter_profile_version == 0 {
            return invalid("an owner manifest", "network adapter profile version 0");
        }
        if self.tap_queue_fds.iter().any(|fd| *fd < 0) {
            return invalid("an owner manifest", "a negative TAP queue descriptor");
        }
        let queues: usize = self
            .spec
            .spec()
            .nics
            .iter()
            .map(|nic| usize::from(nic.queue_pairs))
            .sum();
        if !self.tap_queue_fds.is_empty() && self.tap_queue_fds.len() != queues {
            return invalid(
                "an owner manifest",
                "TAP queue descriptors that do not match the NICs' queues",
            );
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "manifest.test.rs"]
mod tests;
