//! The warm profiles of a standalone node: a tenant's declaration of the stock the node keeps of
//! one of its own templates, the node's builder and retirer of that stock, and the take a public
//! create tries first.
//!
//! - A profile is kept in the node database's metadata, read at the node's start and after each
//!   change, and fed to the engine, whose refill builds what each profile lacks. A profile names
//!   a bare template the node holds, at most 8 a tenant, one a source; a profile whose template
//!   the node no longer holds is kept and builds nothing.
//! - Stock is keyed by the node alone (no cell reads a standalone node's keys): its template's
//!   name, its size, its class and the limits' scope (with the profile's network where it names
//!   one), and a frozen key beside it for the frozen tier.
//! - A public create of a boot tries a take first unless it refuses warm delivery: it binds the
//!   covering profile's network where it names none, waits a quarter of its time at most 3 s, and
//!   on any miss goes on as an ordinary create.
//! - A deleted profile's idle stock is retired at once.

use std::collections::BTreeMap;
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_domain::{SandboxClass, SandboxLimits, Size, WarmScope};
use agentrun_identity::{OperationId, SandboxId, SemanticDigest, TenantId, Uuid};
use agentrun_node::{
    CreateOutcome, CreateRequest, Engine, LifecyclePolicy, StartOptions, StartSource, TakeRequest,
    WarmFailure, WarmProfile,
};
use agentrun_node_store::WriterUse;
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{DomainSnafu, EncodeSnafu, IdentitySnafu, NodeApiError, Result, StoreSnafu};
use crate::start::{CREATE_WAIT, Native, PublicStart, public_network_binding};

/// The node database's metadata key the profiles are kept under.
const PROFILES_KEY: &str = "standalone_warm_profiles";

/// The most profiles a tenant holds.
pub(crate) const PROFILES_MAX: usize = 8;

/// The longest profile ID.
const PROFILE_ID_MAX_BYTES: usize = 128;

/// The longest wait of the take a create tries first.
const TAKE_WAIT_MAX: Duration = Duration::from_secs(3);

/// A profile as the node keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct StoredProfile {
    pub(crate) tenant_id: String,
    pub(crate) profile_id: String,
    pub(crate) request: public::WarmProfileRequest,
    pub(crate) created_at_ms: u64,
    pub(crate) updated_at_ms: u64,
}

/// What a profile's boot source names: its bare template and its size, where it names one.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ProfileSource {
    template: String,
    size: Option<Size>,
}

/// Checks a profile ID: 1 to 128 visible ASCII bytes, no `/`.
pub(crate) fn check_profile_id(id: &str) -> Result<()> {
    let fits = !id.is_empty()
        && id.len() <= PROFILE_ID_MAX_BYTES
        && id.bytes().all(|b| b.is_ascii_graphic() && b != b'/');
    if fits {
        Ok(())
    } else {
        Err(NodeApiError::invalid(
            "a profile ID is 1 to 128 visible ASCII bytes with no `/`",
        ))
    }
}

/// The source a profile's request names: a boot of a bare template, never resizable.
fn source_of(request: &public::WarmProfileRequest) -> Result<ProfileSource> {
    let boot = match &request.source {
        public::WarmSource::BootStart(boot) => boot,
        public::WarmSource::WarmRestoreStart(_) => {
            return Err(NodeApiError::unsupported(
                "stock restored from a startup checkpoint: a standalone node builds none",
            ));
        }
    };
    if boot.template.is_empty() || boot.template.contains('/') {
        return Err(NodeApiError::invalid(
            "a standalone node keeps stock of its own templates, named bare",
        ));
    }
    if boot.vcpus_resize.is_some() || boot.mem_resize.is_some() {
        return Err(NodeApiError::invalid("stock is never resizable"));
    }
    let size = match (boot.vcpus, boot.mem_mib) {
        (None, None) => None,
        (Some(vcpus), Some(mem_mib)) => Some(Size::new(vcpus, mem_mib).context(DomainSnafu)?),
        _ => {
            return Err(NodeApiError::invalid(
                "a boot names vcpus and mem_mib together or neither",
            ));
        }
    };
    Ok(ProfileSource {
        template: boot.template.clone(),
        size,
    })
}

/// The text two profiles of one tenant may not share: the source's canonical digest.
fn source_text(request: &public::WarmProfileRequest) -> Result<String> {
    Ok(crate::start::digest_of("a warm source", &request.source)?.to_string())
}

/// The key of a standalone node's running stock of the bare template `template`.
pub(crate) fn stock_key(
    template: &str,
    size: Size,
    class: SandboxClass,
    limits: &SandboxLimits,
    network: Option<&public::NetworkInput>,
) -> Result<String> {
    let scope = match network {
        Some(network) => {
            let network = serde_json::to_value(network).context(EncodeSnafu {
                what: "a network input",
            })?;
            WarmScope::of_network(limits, &network).context(DomainSnafu)?
        }
        None => WarmScope::of_limits(limits),
    };
    Ok(format!(
        "local:{template}:{size}:{}:{scope}",
        class.as_str()
    ))
}

/// The key of the frozen stock of running key `running`.
pub(crate) fn frozen_key(running: &str) -> String {
    format!("{running}:frozen")
}

/// Every profile the node keeps, of every tenant.
pub(crate) fn read_all<D: Driver + 'static>(engine: &Engine<D>) -> Result<Vec<StoredProfile>> {
    let text = engine
        .store()
        .node()
        .read(|view| view.metadata(PROFILES_KEY))
        .context(StoreSnafu)?;
    match text {
        None => Ok(Vec::new()),
        Some(text) => serde_json::from_str(&text).context(EncodeSnafu {
            what: "the kept warm profiles",
        }),
    }
}

fn write_all<D: Driver + 'static>(engine: &Engine<D>, profiles: &[StoredProfile]) -> Result<()> {
    let text = serde_json::to_string(profiles).context(EncodeSnafu {
        what: "the warm profiles",
    })?;
    engine
        .store()
        .node()
        .write(WriterUse::Metadata, |txn| {
            txn.put_metadata(PROFILES_KEY, &text)
        })
        .context(StoreSnafu)
}

/// The engine's profile of a kept one: its stock built at its size (the template's where it
/// names none) under its network, egress withheld until a take.
fn engine_profile<D: Driver + 'static>(
    engine: &Engine<D>,
    stored: &StoredProfile,
    native: &Native,
) -> Result<WarmProfile> {
    let tenant = TenantId::parse(&stored.tenant_id).context(IdentitySnafu { what: "tenant" })?;
    let source = source_of(&stored.request)?;
    let size = source
        .size
        .or_else(|| engine.template_size(&source.template))
        .ok_or_else(|| {
            NodeApiError::not_found(format!("template {} on this node", source.template))
        })?;
    // A profile that names no network builds its stock under the node's default, and keys it
    // there: its take opens an admission.
    let named = stored
        .request
        .network
        .clone()
        .or_else(|| native.default.as_deref().cloned());
    let network = named
        .as_ref()
        .map(|network| public_network_binding(network, native))
        .transpose()?;
    let class = SandboxClass::LatencySensitive;
    let limits = SandboxLimits::UNLIMITED;
    let key = stock_key(&source.template, size, class, &limits, named.as_ref())?;
    let frozen_count = stored.request.frozen_count.unwrap_or(0);
    let sandbox = SandboxId::from_uuid(tenant, Uuid::now_v7(), engine.identity().node_tag());
    Ok(WarmProfile {
        frozen_key: frozen_key(&key),
        key,
        count: usize::try_from(stored.request.count.saturating_sub(frozen_count))
            .unwrap_or(usize::MAX),
        frozen_count: usize::try_from(frozen_count).unwrap_or(usize::MAX),
        create: CreateRequest {
            sandbox_id: sandbox,
            placement_operation_id: None,
            target_instance: None,
            not_after_ms: None,
            budget: engine.settings().max_create_budget.min(CREATE_WAIT),
            digest: SemanticDigest::of_bytes(sandbox.to_string().as_bytes()),
            source: StartSource::Template {
                reference: source.template,
            },
            size: Some(size),
            vcpus_resize: None,
            mem_resize: None,
            class,
            limits,
            lifecycle: LifecyclePolicy::default(),
            labels: BTreeMap::new(),
            metadata: BTreeMap::new(),
            disk_mib: None,
        },
        network_open: false,
        options: StartOptions {
            network,
            ..StartOptions::default()
        },
        last_failure: None,
    })
}

/// Feeds the engine every kept profile it can build; one whose template the node does not hold
/// builds nothing until a later change feeds it again.
pub(crate) fn feed<D: Driver + 'static>(
    engine: &Engine<D>,
    profiles: &[StoredProfile],
    native: &Native,
) {
    let built = profiles
        .iter()
        .filter_map(|stored| match engine_profile(engine, stored, native) {
            Ok(profile) => Some(profile),
            Err(error) => {
                tracing::warn!(
                    tenant = %stored.tenant_id,
                    profile = %stored.profile_id,
                    %error,
                    "a warm profile builds no stock"
                );
                None
            }
        })
        .collect();
    engine.set_warm_profiles(built);
}

/// At a standalone node's start: the kept profiles, fed to the engine.
pub(crate) fn restore<D: Driver + 'static>(engine: &Engine<D>, native: &Native) {
    match read_all(engine) {
        Ok(profiles) => feed(engine, &profiles, native),
        Err(error) => tracing::warn!(%error, "the kept warm profiles were not read"),
    }
}

fn now_ms<D: Driver + 'static>(engine: &Engine<D>) -> u64 {
    u64::try_from(engine.wall_clock_ms()).unwrap_or(0)
}

/// The public profile of a kept one, with its stock as the warm index counts it and the engine's
/// last failure of it.
pub(crate) fn view<D: Driver + 'static>(
    engine: &Engine<D>,
    stored: &StoredProfile,
    native: &Native,
) -> public::WarmProfile {
    let tenant = TenantId::parse(&stored.tenant_id).ok();
    let profile = engine_profile(engine, stored, native).ok();
    let counts = engine.warm_index().counts();
    let count_of = |key: &str| {
        counts
            .iter()
            .find(|((t, k), _)| Some(*t) == tenant && k == key)
            .map_or((0, 0), |(_, count)| {
                (
                    u64::try_from(count.ready + count.held).unwrap_or(u64::MAX),
                    u64::try_from(count.building).unwrap_or(u64::MAX),
                )
            })
    };
    let (ready, creating, frozen_ready, frozen_creating, last_failure) = match &profile {
        Some(profile) => {
            let (ready, creating) = count_of(&profile.key);
            let (frozen_ready, frozen_creating) = count_of(&profile.frozen_key);
            let failure = engine
                .warm_profiles()
                .into_iter()
                .find(|held| held.key == profile.key)
                .and_then(|held| held.last_failure);
            (
                ready,
                creating,
                frozen_ready,
                frozen_creating,
                failure.map(|failure| public_failure(&failure)),
            )
        }
        None => (
            0,
            0,
            0,
            0,
            Some(public::WarmFailure {
                reason: public::warm_failure::Reason::TemplateUnavailable,
                message: "the node does not hold the profile's template".to_owned(),
                at: i64::try_from(stored.updated_at_ms).unwrap_or(i64::MAX),
            }),
        ),
    };
    public::WarmProfile {
        profile_id: stored.profile_id.clone(),
        source: stored.request.source.clone(),
        count: stored.request.count,
        frozen_count: stored.request.frozen_count.unwrap_or(0),
        network: stored.request.network.clone(),
        ready,
        creating,
        frozen_ready,
        frozen_creating,
        last_failure,
        created_at_ms: stored.created_at_ms,
        updated_at_ms: stored.updated_at_ms,
    }
}

/// The public reason of a build's failure.
fn public_failure(failure: &WarmFailure) -> public::WarmFailure {
    use public::warm_failure::Reason;
    let reason = match failure.code {
        "capacity_unavailable" | "warm_ceiling" | "node_busy" => Reason::CapacityUnavailable,
        "node_infeasible" | "not_found" => Reason::TemplateUnavailable,
        "guest_not_ready" | "sandbox_not_ready" => Reason::NotReady,
        _ => Reason::CreateFailed,
    };
    public::WarmFailure {
        reason,
        message: failure.message.clone(),
        at: failure.at_ms,
    }
}

/// Sets the tenant's profile `id`: checked, kept, fed to the engine; answers it.
pub(crate) fn put<D: Driver + 'static>(
    engine: &Engine<D>,
    tenant: TenantId,
    id: &str,
    request: public::WarmProfileRequest,
    native: &Native,
) -> Result<public::WarmProfile> {
    check_profile_id(id)?;
    let frozen = request.frozen_count.unwrap_or(0);
    if frozen > request.count {
        return Err(NodeApiError::invalid(format!(
            "frozen_count {frozen} exceeds count {}",
            request.count
        )));
    }
    let source = source_of(&request)?;
    if source.size.is_none() && engine.template_size(&source.template).is_none() {
        return Err(NodeApiError::not_found(format!(
            "template {} on this node",
            source.template
        )));
    }
    if let Some(network) = &request.network {
        public_network_binding(network, native)?;
    }
    let text = source_text(&request)?;
    let mut all = read_all(engine)?;
    let mut previous = None;
    let mut held = 0;
    for stored in all.iter().filter(|s| s.tenant_id == tenant.as_str()) {
        if stored.profile_id == id {
            previous = Some(stored.clone());
            continue;
        }
        held += 1;
        if source_text(&stored.request)? == text {
            return Err(NodeApiError::refused(
                agentrun_error::InternalCode::Conflict,
                format!("profile {} already names this source", stored.profile_id),
            ));
        }
    }
    if previous.is_none() && held >= PROFILES_MAX {
        return Err(NodeApiError::invalid(format!(
            "a tenant holds at most {PROFILES_MAX} warm profiles"
        )));
    }
    let now = now_ms(engine);
    let stored = StoredProfile {
        tenant_id: tenant.to_string(),
        profile_id: id.to_owned(),
        request,
        created_at_ms: previous.as_ref().map_or(now, |p| p.created_at_ms),
        updated_at_ms: now,
    };
    all.retain(|s| !(s.tenant_id == tenant.as_str() && s.profile_id == id));
    all.push(stored.clone());
    write_all(engine, &all)?;
    feed(engine, &all, native);
    Ok(view(engine, &stored, native))
}

/// Removes the tenant's profile `id`, retires its idle stock and answers its last view.
pub(crate) fn delete<D: Driver + 'static>(
    engine: &Engine<D>,
    tenant: TenantId,
    id: &str,
    native: &Native,
) -> Result<public::WarmProfile> {
    check_profile_id(id)?;
    let mut all = read_all(engine)?;
    let Some(stored) = all
        .iter()
        .find(|s| s.tenant_id == tenant.as_str() && s.profile_id == id)
        .cloned()
    else {
        return Err(NodeApiError::not_found(format!("warm profile {id}")));
    };
    let keys = engine_profile(engine, &stored, native)
        .ok()
        .map(|profile| [profile.key, profile.frozen_key]);
    all.retain(|s| !(s.tenant_id == tenant.as_str() && s.profile_id == id));
    write_all(engine, &all)?;
    feed(engine, &all, native);
    let last = view(engine, &stored, native);
    if let Some(keys) = keys {
        for stock in engine.warm_index().list() {
            if stock.tenant == tenant
                && keys.contains(&stock.key)
                && stock.claim.is_none()
                && let Err(error) = engine.kill_warm(tenant, stock.sandbox_id)
            {
                tracing::warn!(sandbox = %stock.sandbox_id, %error, "retired stock did not end");
            }
        }
    }
    Ok(last)
}

/// The tenant's profiles in profile ID order after `after`, at most `limit`, and the cursor of
/// the next page.
pub(crate) fn list<D: Driver + 'static>(
    engine: &Engine<D>,
    tenant: TenantId,
    after: Option<&str>,
    limit: usize,
    native: &Native,
) -> Result<public::WarmProfileList> {
    let mut mine: Vec<StoredProfile> = read_all(engine)?
        .into_iter()
        .filter(|s| s.tenant_id == tenant.as_str())
        .filter(|s| after.is_none_or(|after| s.profile_id.as_str() > after))
        .collect();
    mine.sort_by(|a, b| a.profile_id.cmp(&b.profile_id));
    let more = mine.len() > limit;
    mine.truncate(limit);
    let next_cursor = more
        .then(|| mine.last().map(|s| s.profile_id.clone()))
        .flatten();
    Ok(public::WarmProfileList {
        profiles: mine.iter().map(|s| view(engine, s, native)).collect(),
        next_cursor,
    })
}

/// The tenant's profile `id`.
pub(crate) fn get<D: Driver + 'static>(
    engine: &Engine<D>,
    tenant: TenantId,
    id: &str,
    native: &Native,
) -> Result<public::WarmProfile> {
    read_all(engine)?
        .iter()
        .find(|s| s.tenant_id == tenant.as_str() && s.profile_id == id)
        .map(|stored| view(engine, stored, native))
        .ok_or_else(|| NodeApiError::not_found(format!("warm profile {id}")))
}

/// The covering profile of a public create of a boot: the engine's profile of the tenant, the
/// template and the size the create boots at. A create that names no network binds the
/// profile's.
pub(crate) fn cover<D: Driver + 'static>(
    engine: &Engine<D>,
    start: &mut PublicStart,
) -> Option<WarmProfile> {
    let StartSource::Template { reference } = &start.create.source else {
        return None;
    };
    let tenant = start.create.sandbox_id.tenant();
    let size = start
        .create
        .size
        .or_else(|| engine.template_size(reference))?;
    let profile = engine.warm_profiles().into_iter().find(|profile| {
        profile.create.sandbox_id.tenant() == tenant
            && profile.create.source == start.create.source
            && profile.create.size == Some(size)
    })?;
    if start.network.is_none() && start.options.network.is_none() {
        start.options.network = profile.options.network.clone();
    }
    Some(profile)
}

/// The take a public create tries first, of the stock of its covering profile: none where no
/// stock of the create's key serves it, and the create goes on as an ordinary create.
pub(crate) fn take_first<D: Driver + 'static>(
    engine: &Engine<D>,
    start: &PublicStart,
    profile: &WarmProfile,
    wait: Duration,
) -> Option<CreateOutcome> {
    let create = &start.create;
    let StartSource::Template { reference } = &create.source else {
        return None;
    };
    let size = create.size.or_else(|| engine.template_size(reference))?;
    let key = match &start.network {
        // A create that names no network takes the profile's: its stock's key.
        None if create.class == profile.create.class && create.limits == profile.create.limits => {
            profile.key.clone()
        }
        None => return None,
        Some(network) => {
            stock_key(reference, size, create.class, &create.limits, Some(network)).ok()?
        }
    };
    if key != profile.key {
        return None;
    }
    let budget = (wait / 4).min(TAKE_WAIT_MAX);
    if budget.is_zero() {
        return None;
    }
    let take = TakeRequest {
        operation_id: OperationId::new_create(),
        target_instance: None,
        tenant: create.sandbox_id.tenant(),
        key,
        offered: None,
        budget,
        lifecycle: create.lifecycle.clone(),
        labels: create.labels.clone(),
        metadata: create.metadata.clone(),
        restart_application: start.options.restart_application,
    };
    match engine.take_with(take, start.options.clone()) {
        Ok(outcome) => Some(outcome),
        Err(error) => {
            tracing::debug!(%error, "a create's take found no stock: it boots");
            None
        }
    }
}

#[cfg(test)]
#[path = "profiles.test.rs"]
mod tests;
