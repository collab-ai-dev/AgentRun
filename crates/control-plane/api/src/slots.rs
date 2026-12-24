//! The mount slots of a registered template's version: the live mounts each create of it binds.
//!
//! A registration's slots are checked together before they are stored. A create of the version
//! binds each of its providers' mounts to the slot of its name before anything is charged or
//! placed: the mount takes from the slot what it leaves out, may repeat what the slot fixes and
//! ask for less access, and nothing else. A node gets complete mounts, and the slots only to hold
//! an empty directory at each fixed path.

use std::collections::BTreeMap;

use agentrun_api::models as public;
use agentrun_domain::{
    BoundSlot, GuestPath, MountAccess, MountSlots, ProviderName, SlotName, SlotRequest, Volume,
};
use agentrun_error::PublicCode;
use agentrun_internal_api::models as internal;
use agentrun_scheduling::MountDemand;
use serde::Serialize;

use crate::error::{ApiError, Result};

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::refused(PublicCode::InvalidRequest, message)
}

/// The slots `declared` names, checked together.
pub fn checked<S: Serialize>(declared: Option<&[S]>) -> Result<MountSlots> {
    let Some(declared) = declared else {
        return Ok(MountSlots::default());
    };
    serde_json::to_value(declared)
        .and_then(serde_json::from_value)
        .map_err(|error| invalid(format!("mount_slots: {error}")))
}

/// The slots a create that runs `start` of the version `record` binds. A snapshot carries the
/// mounts its sandbox had. A stored version whose slots do not hold together starts nothing.
pub fn of_version(
    start: &internal::NodeStart,
    record: Option<&internal::StoreTemplateRecord>,
) -> Result<MountSlots> {
    match start {
        internal::NodeStart::NodeBootRegistered(_)
        | internal::NodeStart::NodeRestoreStartupRegistered(_) => {
            checked(record.and_then(|record| record.mount_slots.as_deref()))
                .map_err(|error| invalid(format!("the template's version: {error}")))
        }
        internal::NodeStart::NodeBootConfigured(_)
        | internal::NodeStart::NodeRestoreStartupLocal(_)
        | internal::NodeStart::NodeRestoreSnapshotConfigured(_)
        | internal::NodeStart::NodeRestoreSnapshotRegistered(_) => Ok(MountSlots::default()),
    }
}

/// Binds the providers' mounts among `mounts` to `slots` by name and completes each from its
/// slot. Where the version declares no slot, each mount names all of itself.
pub fn bind(slots: &MountSlots, mounts: Option<&mut Vec<public::MountDeclaration>>) -> Result<()> {
    if slots.as_slice().is_empty() {
        return Ok(());
    }
    let mut providers: Vec<&mut public::MountDeclaration> = mounts
        .into_iter()
        .flatten()
        .filter(|mount| mount.source.kind == public::MountSourceKind::Provider)
        .collect();
    let asked = providers
        .iter()
        .map(|mount| asked_of(mount))
        .collect::<Result<Vec<_>>>()?;
    let bound = slots
        .bind(&asked)
        .map_err(|error| invalid(error.to_string()))?;
    for (mount, slot) in providers.iter_mut().zip(&bound) {
        complete(mount, slot);
    }
    Ok(())
}

fn asked_of(mount: &public::MountDeclaration) -> Result<SlotRequest> {
    let field = |field: &str, error: agentrun_domain::DomainError| {
        invalid(format!("the mount {:?}: {field}: {error}", mount.name))
    };
    let source = &mount.source;
    Ok(SlotRequest {
        name: SlotName::parse(&mount.name).map_err(|e| field("name", e))?,
        provider: source
            .provider
            .as_deref()
            .map(ProviderName::parse)
            .transpose()
            .map_err(|e| field("provider", e))?,
        guest_path: mount
            .guest_path
            .as_deref()
            .map(GuestPath::parse)
            .transpose()
            .map_err(|e| field("guest_path", e))?,
        volume: source
            .volume
            .as_deref()
            .map(Volume::parse)
            .transpose()
            .map_err(|e| field("volume", e))?,
        access: source.access.map(|access| match access {
            public::MountAccess::ReadOnly => MountAccess::ReadOnly,
            public::MountAccess::Exclusive => MountAccess::Exclusive,
            public::MountAccess::SharedWrite => MountAccess::SharedWrite,
        }),
    })
}

fn complete(mount: &mut public::MountDeclaration, slot: &BoundSlot) {
    mount.guest_path = Some(slot.guest_path().to_string());
    mount.source.provider = Some(slot.provider().to_string());
    mount.source.volume = Some(slot.volume().to_string());
    mount.source.access = Some(match slot.access() {
        MountAccess::ReadOnly => public::MountAccess::ReadOnly,
        MountAccess::Exclusive => public::MountAccess::Exclusive,
        MountAccess::SharedWrite => public::MountAccess::SharedWrite,
    });
}

/// What stock of the version asks of its node: it is built with no mount, where the takes that
/// must bind one find its provider.
pub fn stock_demand(slots: &MountSlots) -> Vec<MountDemand> {
    let mut demand: BTreeMap<String, u32> = BTreeMap::new();
    for slot in slots.as_slice().iter().filter(|slot| slot.required()) {
        *demand.entry(slot.provider().to_string()).or_insert(0) += 1;
    }
    demand
        .into_iter()
        .map(|(provider, count)| MountDemand { provider, count })
        .collect()
}

#[cfg(test)]
#[path = "slots.test.rs"]
mod tests;
