//! A node-configured template's mount slots: the live mounts each create of the template binds.
//!
//! - **Registration** checks the slots together (at most 16, unique by name, fixed guest paths
//!   neither reserved, equal nor nested) and keeps them in the template's row.
//! - **A create** of the template binds each of its provider mounts to the slot of its name: a
//!   fixed field may be repeated but not changed, and the access is the slot's or reads only. A
//!   provider mount that names no slot, and a required slot left unbound, are refused before
//!   anything is admitted. A template that declares no slot binds nothing.

use agentrun_domain::{MountSlot, MountSlots, SlotName, SlotRequest};
use agentrun_mounts::{Declaration, Source, SourceKind};

use crate::error::{EngineError, Result};

/// The row's `mounts` section: the mounts a start admitted and their capture policy, which a
/// restarted process restores ([`crate::subsystems::MountPlane::restore`]). A start with no mount
/// writes none.
pub(crate) fn mounts_section(
    mounts: &crate::subsystems::LiveMounts,
) -> Result<Option<agentrun_node_store::Section>> {
    if mounts.is_empty() {
        return Ok(None);
    }
    crate::engine::section(mounts)
}

/// The mounts a row's `mounts` section keeps.
pub(crate) fn mounts_of(
    entry: &agentrun_node_store::SandboxEntry,
) -> Option<crate::subsystems::LiveMounts> {
    entry.record.mounts.as_ref()?.decode().ok()
}

/// The live mounts a row's start bound, with their capture policy: what a restore of the sandbox
/// on another node binds again. None where it bound none; the scratch disks go with its
/// checkpoint.
pub fn row_live_mounts(
    entry: &agentrun_node_store::SandboxEntry,
) -> Option<crate::subsystems::LiveMounts> {
    let mut mounts = mounts_of(entry)?;
    mounts
        .mounts
        .retain(|declaration| declaration.kind() == SourceKind::Provider);
    (!mounts.is_empty()).then_some(mounts)
}

fn invalid(what: impl Into<String>) -> EngineError {
    EngineError::invalid(what.into())
}

/// The slots a registration declares, checked together.
pub fn check_slots(declared: &[serde_json::Value]) -> Result<MountSlots> {
    let slots = declared
        .iter()
        .map(|value| {
            serde_json::from_value::<MountSlot>(value.clone())
                .map_err(|error| invalid(format!("a mount slot: {error}")))
        })
        .collect::<Result<Vec<_>>>()?;
    MountSlots::new(slots).map_err(|error| invalid(format!("the mount slots: {error}")))
}

/// Binds a create's provider mounts to `slots`.
pub fn bind_slots(slots: &MountSlots, mounts: &[Declaration]) -> Result<()> {
    if slots.as_slice().is_empty() {
        return Ok(());
    }
    let requests = mounts
        .iter()
        .filter_map(|declaration| match declaration.source() {
            Source::Provider(mount) => Some((declaration, mount)),
            _ => None,
        })
        .map(|(declaration, mount)| {
            Ok(SlotRequest {
                name: SlotName::parse(declaration.name().as_str()).map_err(|error| {
                    invalid(format!("mount {}: {error}", declaration.name().as_str()))
                })?,
                provider: Some(mount.provider.clone()),
                guest_path: Some(declaration.guest_path().clone()),
                volume: Some(mount.volume.clone()),
                access: Some(mount.access),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    slots
        .bind(&requests)
        .map(drop)
        .map_err(|error| invalid(format!("the template's mount slots: {error}")))
}

#[cfg(test)]
#[path = "slots.test.rs"]
mod tests;
