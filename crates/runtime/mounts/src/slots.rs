//! The binding of a create's live mounts to its template version's mount slots. A template
//! carries no provider mount: a version declares slots, each create binds them, and every boot
//! of the version places a read-only placeholder at each fixed slot path.

use agentrun_domain::{GuestPath, MountAccess, MountSlots, ProviderName, SlotRequest, Volume};
use snafu::ResultExt;

use crate::declaration::{
    Declaration, DeclarationFields, MountName, ProviderMount, SecretRef, SnapshotPolicy, Source,
    Subpath,
};
use crate::error::{DomainSnafu, Result, invalid};

/// A create's live mount before its binding: what it names of the slot, and what a slot always
/// leaves open (subpath, credential, cache).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LiveMountRequest {
    /// The mount's name: the slot it binds, where the version declares slots.
    pub name: MountName,
    pub provider: Option<ProviderName>,
    pub guest_path: Option<GuestPath>,
    pub volume: Option<Volume>,
    /// The access asked; absent is the slot's, or `read_only` where no slot binds the mount.
    pub access: Option<MountAccess>,
    pub subpath: Option<Subpath>,
    pub secret_ref: Option<SecretRef>,
    pub cache: Option<bool>,
}

/// Binds a create's live mounts to its version's slots and answers their declarations.
///
/// Where the version declares slots, each mount names one once, every required slot is bound,
/// a fixed field may be repeated but not changed, and the access is the slot's or `read_only`.
/// Where it declares none, each mount names its provider, volume and guest path itself.
pub fn bind_live_mounts(
    slots: &MountSlots,
    requests: &[LiveMountRequest],
) -> Result<Vec<Declaration>> {
    if slots.as_slice().is_empty() {
        return requests.iter().map(unslotted).collect();
    }
    let slot_requests: Vec<SlotRequest> = requests
        .iter()
        .map(|request| SlotRequest {
            name: request.name.clone(),
            provider: request.provider.clone(),
            guest_path: request.guest_path.clone(),
            volume: request.volume.clone(),
            access: request.access,
        })
        .collect();
    let bound = slots.bind(&slot_requests).context(DomainSnafu {
        what: "the live mounts' slots",
    })?;
    bound
        .iter()
        .zip(requests)
        .map(|(slot, request)| {
            declaration(
                request,
                slot.provider().clone(),
                slot.volume().clone(),
                slot.guest_path().clone(),
                slot.access(),
            )
        })
        .collect()
}

fn unslotted(request: &LiveMountRequest) -> Result<Declaration> {
    let (Some(provider), Some(volume), Some(guest_path)) = (
        request.provider.clone(),
        request.volume.clone(),
        request.guest_path.clone(),
    ) else {
        return invalid(
            "a live mount",
            format!(
                "mount `{}` binds no slot and names no provider, volume or guest path",
                request.name
            ),
        );
    };
    declaration(
        request,
        provider,
        volume,
        guest_path,
        request.access.unwrap_or(MountAccess::ReadOnly),
    )
}

fn declaration(
    request: &LiveMountRequest,
    provider: ProviderName,
    volume: Volume,
    guest_path: GuestPath,
    access: MountAccess,
) -> Result<Declaration> {
    Declaration::new(DeclarationFields {
        name: request.name.clone(),
        guest_path,
        source: Source::Provider(ProviderMount {
            provider,
            volume,
            subpath: request.subpath.clone(),
            secret_ref: request.secret_ref.clone(),
            access,
        }),
        snapshot_policy: SnapshotPolicy::Excluded,
        device_profile: None,
        cache: request.cache,
        cache_secs: None,
        cache_lookups: None,
    })
}

/// The read-only placeholders every boot of a version places: one at each fixed slot path, so
/// startup checkpoints and stock hold them, bound or not.
pub fn placeholders(slots: &MountSlots) -> Vec<GuestPath> {
    slots.placeholders().cloned().collect()
}

#[cfg(test)]
#[path = "slots.test.rs"]
mod tests;
