//! The node's inventory: its identity, catalog, what it sells, its capabilities and what it
//! restores. Its revision is the engine's start, and moves on within the process when the remote
//! process starts or stops serving (a served root and device memory are stated served while it
//! serves and withdrawn while it is down, and an assembled root is always served), and when the
//! node gains or loses an address family of its network.

use agentrun_artifact_format::GuestOperation;
use agentrun_domain::NodeCapability;
use agentrun_fact_wire::FACT_PLANE;
use agentrun_fact_wire::convert::wire_resource_vector;
use agentrun_fact_wire::limits;
use agentrun_fact_wire::node::v1 as facts;
use agentrun_internal_api::models as internal;
use agentrun_node::Engine;
use agentrun_scheduling::{NodeKind, VirtRequirement};
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::error::{LaunchSnafu, NodeApiError, Result};
use crate::facts::report::CatalogIndex;
use crate::settings::NodeApiSettings;

/// What a node reaches its network over.
pub trait NetworkReach: std::fmt::Debug + Send + Sync {
    /// The requirements of a sandbox's network that the node meets now.
    fn reached(&self) -> Vec<internal::NodeNetworkRequirement>;
}

/// What the remote process serves now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RemoteServes {
    /// Roots, which stand on its devices.
    pub(crate) roots: bool,
    /// Memory: from its devices, or by a pager where it presents none.
    pub(crate) memory: bool,
}

/// What of an inventory moves while the process runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Standing {
    /// What the remote process serves.
    pub(crate) remote: RemoteServes,
    /// The requirements of a sandbox's network the node meets.
    pub(crate) reached: Vec<internal::NodeNetworkRequirement>,
    /// The live mount providers whose server just failed to run.
    pub(crate) away: Vec<String>,
}

/// The capabilities the node states: the settings', its backend's, the guests it boots (none
/// where it has nothing to boot a registered template from) with their exact runtime, whether it
/// cuts the disk of its guests alone and whether a disk there keeps versions, the
/// vCPU kind its restore format names (`virt.hardware`, `virt.pvm`) and what its network reaches,
/// sorted, once each.
pub(crate) fn capabilities<D: Driver + 'static>(
    engine: &Engine<D>,
    settings: &NodeApiSettings,
    reached: &[internal::NodeNetworkRequirement],
) -> Vec<String> {
    let matrix = engine.driver().capabilities();
    let mut stated = vec![NodeCapability::Backend(matrix.backend.as_str())];
    if let Some(base) = &engine.settings().guest_base {
        let system = base.runtime.os.as_str();
        stated.push(NodeCapability::GuestSystem(system));
        stated.push(NodeCapability::Guest(
            system,
            base.runtime.architecture.as_str(),
        ));
    }
    let profile = engine.settings().guest_profile();
    if matrix.disk_capture && profile.admits(GuestOperation::DiskSnapshot) {
        stated.push(NodeCapability::DiskCapture);
    }
    if matrix.disk_versions {
        stated.push(NodeCapability::DiskVersions);
    }
    let mut capabilities = settings.capabilities.clone();
    capabilities.extend(stated.iter().map(ToString::to_string));
    capabilities.extend(reached.iter().map(ToString::to_string));
    if let Some(base) = &engine.settings().guest_base {
        capabilities.push(base.runtime_of_roots().capability());
    }
    if let Some(link) = engine.guest_link() {
        capabilities.push(NodeCapability::GuestLink(&link).to_string());
    }
    if let Some(virt) = engine.driver().restore_format_key().projected().virt() {
        capabilities.push(format!("virt.{}", virt.as_str()));
    }
    capabilities.sort();
    capabilities.dedup();
    capabilities
}

/// The CPU templates the node's guests run under: the configured one or the pinned template as
/// the current, and the templates the driver qualified at the engine's start, as many as a node
/// may state. The driver is not asked again: it qualifies the node's catalog once, and asking it with none would put
/// the node back on its derived template.
pub(crate) fn cpu_templates<D: Driver + 'static>(
    engine: &Engine<D>,
    settings: &NodeApiSettings,
) -> (String, Vec<String>) {
    let set = engine.cpu_templates();
    let current = if settings.cpu_template.is_empty() {
        set.pinned.to_string()
    } else {
        settings.cpu_template.clone()
    };
    let mut qualified: Vec<String> = set
        .qualified
        .iter()
        .chain(std::iter::once(&set.pinned))
        .map(ToString::to_string)
        .collect();
    qualified.sort();
    qualified.dedup();
    qualified.truncate(limits::CPU_TEMPLATES);
    (current, qualified)
}

/// The restore format the node writes and reads now, as its family and revision. A checkpoint it
/// wrote earlier has its own, which its record keeps.
pub(crate) fn restore_format<D: Driver + 'static>(engine: &Engine<D>) -> internal::RestoreFormat {
    engine.restore_format()
}

/// Whether a node whose format is `own` reads what was saved as `saved`.
pub(crate) fn reads_format(own: &internal::RestoreFormat, saved: &internal::RestoreFormat) -> bool {
    own.family == saved.family && own.revision >= saved.revision && gives_link(own, saved)
}

/// Whether a node of the format `own` gives its guests the link that what was saved as `saved`
/// holds, where it holds one.
fn gives_link(own: &internal::RestoreFormat, saved: &internal::RestoreFormat) -> bool {
    saved.guest_link.is_none() || saved.guest_link == own.guest_link
}

/// Refuses what was saved as `saved` on a node whose format is `own` and does not read it.
pub(crate) fn check_format(
    own: &internal::RestoreFormat,
    saved: &internal::RestoreFormat,
) -> crate::error::Result<()> {
    if reads_format(own, saved) {
        return Ok(());
    }
    if !gives_link(own, saved) {
        return Err(NodeApiError::refused(
            agentrun_error::InternalCode::Infeasible,
            "the saved guest holds another network link than this node gives its guests",
        ));
    }
    Err(NodeApiError::refused(
        agentrun_error::InternalCode::Infeasible,
        format!(
            "restore format {} revision {} is not read by this node, which has {} revision {}",
            saved.family, saved.revision, own.family, own.revision
        ),
    ))
}

/// Refuses a start whose tenant requires a node of another kind than the inventory states, or of
/// any kind where it states none. Its sender chose the node by the same rule: this holds the
/// sender that did not.
pub(crate) fn check_kind<D: Driver + 'static>(
    engine: &Engine<D>,
    settings: &NodeApiSettings,
    asked: internal::TenantVirt,
) -> Result<()> {
    let required = match asked {
        internal::TenantVirt::Any => return Ok(()),
        internal::TenantVirt::Hardware => VirtRequirement::Hardware,
        internal::TenantVirt::Pvm => VirtRequirement::Pvm,
    };
    let stated = capabilities(engine, settings, &[]);
    let own = NodeKind::of_capabilities(stated.iter().map(String::as_str));
    if own.is_some_and(|own| required.admits(own)) {
        return Ok(());
    }
    let own = own.map_or("unknown", NodeKind::as_str);
    Err(NodeApiError::refused(
        agentrun_error::InternalCode::NodeInfeasible,
        format!("the tenant requires a node of kind {asked}, and this node's kind is {own}"),
    ))
}

/// The live mount providers the mount plane registers, by name, each with its limit, and the
/// live mounts each holds now: the inventory's order is the mounts section's.
pub(crate) fn mount_providers(
    plane: Option<&agentrun_mounts::MountPlane>,
) -> Vec<(String, u32, u32)> {
    let Some(plane) = plane else {
        return Vec::new();
    };
    let room = plane.room();
    plane
        .providers()
        .live_providers()
        .map(|(name, live)| (name.to_string(), live.spec.max_mounts, room.held(name)))
        .collect()
}

/// The live mount providers whose server just failed to run on this node, by name.
pub(crate) fn providers_away(plane: Option<&agentrun_mounts::MountPlane>) -> Vec<String> {
    plane.map_or_else(Vec::new, |plane| {
        let live = plane.providers().live_providers();
        live.filter(|(_, live)| live.provider.is_away())
            .map(|(name, _)| name.to_string())
            .collect()
    })
}

fn memory_backend(backend: internal::RemoteMemoryBackend) -> facts::MemoryBackend {
    match backend {
        internal::RemoteMemoryBackend::Device => facts::MemoryBackend::Device,
    }
}

fn root_realization(realization: internal::RootfsRealization) -> facts::RootRealization {
    match realization {
        internal::RootfsRealization::Served => facts::RootRealization::Served,
        internal::RootfsRealization::Assembled => facts::RootRealization::Assembled,
    }
}

/// The memory backends and root realizations a node states, each served now or withdrawn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Sources {
    pub(crate) memory_backends: Vec<i32>,
    pub(crate) withdrawn_memory_backends: Vec<i32>,
    pub(crate) root_realizations: Vec<i32>,
    pub(crate) withdrawn_root_realizations: Vec<i32>,
}

fn sorted(mut values: Vec<i32>) -> Vec<i32> {
    values.sort_unstable();
    values.dedup();
    values
}

/// Whether the settings state anything the remote process serves: a served root or a memory
/// backend. A node that states none has an inventory the remote process never moves.
pub(crate) fn states_remote(settings: &NodeApiSettings) -> bool {
    !settings.memory_backends.is_empty()
        || settings
            .root_realizations
            .contains(&internal::RootfsRealization::Served)
}

/// What the settings state of memory and roots while the remote process `serves` so much: every
/// memory backend reads through it, a served root stands on its devices and an assembled one on
/// none. A start names the one backend there is, whichever way the node reads through it.
pub(crate) fn sources(settings: &NodeApiSettings, serves: RemoteServes) -> Sources {
    let memory: Vec<i32> = settings
        .memory_backends
        .iter()
        .map(|backend| memory_backend(*backend) as i32)
        .collect();
    let (roots, withdrawn_roots): (Vec<_>, Vec<_>) =
        settings.root_realizations.iter().partition(|realization| {
            serves.roots || **realization == internal::RootfsRealization::Assembled
        });
    let root = |realizations: Vec<&internal::RootfsRealization>| {
        sorted(
            realizations
                .into_iter()
                .map(|realization| root_realization(*realization) as i32)
                .collect(),
        )
    };
    let (memory_backends, withdrawn_memory_backends) = if serves.memory {
        (sorted(memory), Vec::new())
    } else {
        (Vec::new(), sorted(memory))
    };
    Sources {
        memory_backends,
        withdrawn_memory_backends,
        root_realizations: root(roots),
        withdrawn_root_realizations: root(withdrawn_roots),
    }
}

/// The inventory's revision within the process: the process's start, one more each time what
/// moves of the inventory is another.
#[derive(Debug, Default)]
pub(crate) struct Revision {
    seen: parking_lot::Mutex<(Option<Standing>, u64)>,
}

impl Revision {
    /// The revision once the node was seen at `standing`: `base`, plus each change seen since.
    pub(crate) fn at(&self, base: u64, standing: &Standing) -> u64 {
        let mut seen = self.seen.lock();
        if seen.0.as_ref() != Some(standing) {
            if seen.0.is_some() {
                seen.1 = seen.1.saturating_add(1);
            }
            seen.0 = Some(standing.clone());
        }
        base.max(1).saturating_add(seen.1)
    }
}

/// The origins the node states: sorted, once each, none empty.
pub(crate) fn origins(settings: &NodeApiSettings) -> Vec<String> {
    let mut origins: Vec<String> = settings
        .origins
        .iter()
        .filter(|origin| !origin.is_empty())
        .cloned()
        .collect();
    origins.sort();
    origins.dedup();
    origins
}

/// The inventory of `engine`.
pub(crate) fn inventory<D: Driver + 'static>(
    engine: &Engine<D>,
    settings: &NodeApiSettings,
    catalog: &CatalogIndex,
    revision: u64,
    standing: &Standing,
) -> Result<facts::NodeInventory> {
    let identity = engine.identity();
    let allocatable = engine
        .settings()
        .ceiling
        .to_resource_vector()
        .context(LaunchSnafu)?;
    let beat_interval_secs =
        u32::try_from(settings.beat_interval.as_secs().max(1)).unwrap_or(u32::MAX);
    let format = restore_format(engine);
    let sources = sources(settings, standing.remote);
    let (current_template, qualified_templates) = cpu_templates(engine, settings);
    Ok(facts::NodeInventory {
        version: Some(FACT_PLANE),
        node_id: identity.node_id().to_string(),
        instance_uid: identity.instance().to_string(),
        node_tag: identity.node_tag().to_string(),
        domain_id: settings.domain_id.clone(),
        inventory_revision: revision.max(1),
        catalog: Some(catalog.wire().clone()),
        allocatable: Some(wire_resource_vector(&allocatable)),
        capabilities: capabilities(engine, settings, &standing.reached),
        beat_interval_secs,
        cpu: Some(facts::NodeCpu {
            current_template,
            qualified_templates,
        }),
        restore_formats: vec![facts::RestoreFormat {
            family: format.family,
            revision: format.revision,
        }],
        origins: origins(settings),
        memory_backends: sources.memory_backends,
        withdrawn_memory_backends: sources.withdrawn_memory_backends,
        root_realizations: sources.root_realizations,
        withdrawn_root_realizations: sources.withdrawn_root_realizations,
        agent_wires: settings.agent_wires.clone(),
        mount_providers: mount_providers(settings.mount_plane.as_deref())
            .into_iter()
            .map(|(name, max_mounts, _)| facts::MountProvider {
                withdrawn: standing.away.contains(&name),
                name,
                max_mounts,
            })
            .collect(),
        peer_endpoint_key: settings
            .peer_key
            .get()
            .map(|key| key.to_vec())
            .unwrap_or_default(),
    })
}

#[cfg(test)]
#[path = "inventory.test.rs"]
mod tests;
