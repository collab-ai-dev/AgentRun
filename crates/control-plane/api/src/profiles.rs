//! The warm profiles of an installed policy snapshot, as a create asks them.
//!
//! A create asks a tenant's profiles two questions, and their answers rest on different things:
//!
//! - **Which network does it run under when it names none?** That of the profile whose source is
//!   written the same: the same kind, template and size, each as its owner wrote it. Nothing is
//!   resolved, so publishing a version never moves a tenant to another network, and no other field
//!   of the create changes the answer.
//! - **Which profile's stock can serve it?** One that resolves to the same start: the same version
//!   of the template and, for a boot, the same size, whatever text either was written with. Of
//!   several, the one written as the create is comes first.
//!
//! The index is built once, when a snapshot is installed, from the template records the snapshot
//! carries for its profiles, so neither question reads anything.

use std::sync::Arc;

use agentrun_api::models as public;
use agentrun_error::PublicCode;
use agentrun_identity::TenantId;
use agentrun_internal_api::models as internal;
use ahash::AHashMap;

use crate::answer::same_shape;
use crate::error::{ApiError, Result};

/// A source as its owner wrote it: its kind, its template and its size, `-` for a size it does not
/// name. A create's resize maxima are no part of it: no profile names any.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SourceText(String);

impl SourceText {
    fn boot(template: &str, vcpus: Option<u32>, mem_mib: Option<u64>) -> Self {
        let part = |n: Option<u64>| n.map_or_else(|| "-".to_owned(), |n| n.to_string());
        SourceText(format!(
            "boot {} {} {template}",
            part(vcpus.map(u64::from)),
            part(mem_mib)
        ))
    }

    fn restore(template: &str) -> Self {
        SourceText(format!("restore {template}"))
    }

    /// The text of a profile's source.
    pub fn of_profile(source: &internal::WarmSource) -> Self {
        match source {
            internal::WarmSource::BootStart(boot) => {
                Self::boot(&boot.template, boot.vcpus, boot.mem_mib)
            }
            internal::WarmSource::WarmRestoreStart(restore) => Self::restore(&restore.template),
        }
    }

    /// The text of a create's source; none for a restore of a named snapshot, which no profile
    /// names.
    pub fn of_create(source: &public::CreateSource) -> Option<Self> {
        match source {
            public::CreateSource::BootSource(boot) => {
                Some(Self::boot(&boot.template, boot.vcpus, boot.mem_mib))
            }
            public::CreateSource::RestoreSource(restore) => match restore.from {
                public::RestoreFrom::StartupRestore(_) => Some(Self::restore(&restore.template)),
                public::RestoreFrom::SnapshotRestore(_) => None,
            },
        }
    }
}

/// A warm profile, and what its source names now.
#[derive(Debug, Clone)]
pub struct ResolvedProfile {
    /// The profile, as the store holds it.
    pub profile: internal::StoreWarmProfile,
    /// Its source, as its owner wrote it.
    pub text: SourceText,
    /// The version its source names now, as the tenant reads it: the latest, or for a restore the
    /// highest with a ready startup checkpoint. None where the tenant reads none.
    pub record: Option<Arc<internal::StoreTemplateRecord>>,
    network: Option<public::NetworkInput>,
}

impl ResolvedProfile {
    /// `profile`, whose source names `record` now.
    pub fn of(
        profile: &internal::StoreWarmProfile,
        record: Option<Arc<internal::StoreTemplateRecord>>,
    ) -> Self {
        let network = profile.network.as_ref().and_then(|network| {
            same_shape("network", network)
                .inspect_err(|error| {
                    tracing::error!(tenant = %profile.tenant_id, profile = %profile.id, %error,
                        "a warm profile's network does not decode: creates of its source are refused");
                })
                .ok()
        });
        ResolvedProfile {
            text: SourceText::of_profile(&profile.source),
            profile: profile.clone(),
            record,
            network,
        }
    }

    /// The network the profile names. One that names a network this replica cannot read is an
    /// error: a create never runs under another in its place.
    pub fn network(&self) -> Result<Option<&public::NetworkInput>> {
        if self.network.is_none() && self.profile.network.is_some() {
            return Err(ApiError::refused(
                PublicCode::Internal,
                format!(
                    "the network of the warm profile {} cannot be read",
                    self.profile.id
                ),
            ));
        }
        Ok(self.network.as_ref())
    }
}

/// Every tenant's warm profiles, in the snapshot's order.
#[derive(Debug, Default)]
pub struct WarmProfiles {
    by_tenant: AHashMap<TenantId, Vec<Arc<ResolvedProfile>>>,
}

impl WarmProfiles {
    /// The index of a snapshot's profiles, each with the record the snapshot carries for it.
    pub fn of(snapshot: &internal::TenantPolicySnapshot) -> Self {
        let records: AHashMap<(&str, &str, bool), Arc<internal::StoreTemplateRecord>> = snapshot
            .warm_templates
            .iter()
            .filter_map(|view| {
                let ready = view.kind == internal::WarmTemplateKind::ReadySnapshot;
                let record = view.record.as_ref()?;
                Some((
                    (view.tenant_id.as_str(), view.template.as_str(), ready),
                    Arc::new(record.clone()),
                ))
            })
            .collect();
        let mut by_tenant: AHashMap<TenantId, Vec<Arc<ResolvedProfile>>> = AHashMap::new();
        for profile in &snapshot.warm_profiles {
            let Ok(tenant) = TenantId::parse(&profile.tenant_id) else {
                continue;
            };
            let (template, ready) = match &profile.source {
                internal::WarmSource::BootStart(boot) => (boot.template.as_str(), false),
                internal::WarmSource::WarmRestoreStart(restore) => {
                    (restore.template.as_str(), true)
                }
            };
            let record = records
                .get(&(profile.tenant_id.as_str(), template, ready))
                .cloned();
            by_tenant
                .entry(tenant)
                .or_default()
                .push(Arc::new(ResolvedProfile::of(profile, record)));
        }
        WarmProfiles { by_tenant }
    }

    /// The profiles of `tenant`.
    pub fn of_tenant(&self, tenant: TenantId) -> &[Arc<ResolvedProfile>] {
        self.by_tenant.get(&tenant).map_or(&[], Vec::as_slice)
    }

    /// The profile of `tenant` whose source is written as `text`.
    pub fn written(&self, tenant: TenantId, text: &SourceText) -> Option<&Arc<ResolvedProfile>> {
        self.of_tenant(tenant).iter().find(|p| p.text == *text)
    }
}

#[cfg(test)]
#[path = "profiles.test.rs"]
mod tests;
