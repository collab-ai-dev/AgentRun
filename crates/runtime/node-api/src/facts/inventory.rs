//! The node's inventory: its identity, catalog, what it sells, its capabilities and what it
//! restores. It moves only with the process: its revision is the engine's start.

use agentrun_fact_wire::FACT_PLANE;
use agentrun_fact_wire::convert::wire_resource_vector;
use agentrun_fact_wire::node::v1 as facts;
use agentrun_internal_api::models as internal;
use agentrun_node::Engine;
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::error::{LaunchSnafu, Result};
use crate::facts::report::CatalogIndex;
use crate::settings::NodeApiSettings;

/// The capabilities the node states: the settings', its backend's and the vCPU kind its restore
/// format names (`virt.hardware`, `virt.pvm`), sorted, once each.
pub(crate) fn capabilities<D: Driver + 'static>(
    engine: &Engine<D>,
    settings: &NodeApiSettings,
) -> Vec<String> {
    let backend = engine.driver().capabilities().backend.as_str();
    let mut capabilities = settings.capabilities.clone();
    capabilities.push(format!("backend.{backend}"));
    if let Some(virt) = engine.driver().restore_format_key().projected().virt() {
        capabilities.push(format!("virt.{}", virt.as_str()));
    }
    capabilities.sort();
    capabilities.dedup();
    capabilities
}

/// The CPU templates the node's guests run under: the configured one or the driver's pinned
/// template as the current, and every template the driver qualified. None where the driver
/// states none.
pub(crate) fn cpu_templates<D: Driver + 'static>(
    engine: &Engine<D>,
    settings: &NodeApiSettings,
) -> Option<(String, Vec<String>)> {
    let set = engine.driver().cpu_templates(None).ok();
    let current = if settings.cpu_template.is_empty() {
        set.as_ref()?.pinned.to_string()
    } else {
        settings.cpu_template.clone()
    };
    let mut qualified: Vec<String> = set
        .iter()
        .flat_map(|set| {
            set.qualified
                .iter()
                .chain(std::iter::once(&set.pinned))
                .map(ToString::to_string)
        })
        .collect();
    qualified.sort();
    qualified.dedup();
    Some((current, qualified))
}

/// The restore format the node writes and reads, as its family and revision.
pub(crate) fn restore_format<D: Driver + 'static>(engine: &Engine<D>) -> internal::RestoreFormat {
    let key = engine.driver().restore_format_key();
    let projected = key.projected();
    internal::RestoreFormat {
        family: projected.family().to_owned(),
        revision: projected.revision(),
        virt: projected.virt().and_then(|virt| match virt.as_str() {
            "hardware" => Some(internal::Virt::Hardware),
            "pvm" => Some(internal::Virt::Pvm),
            _ => None,
        }),
    }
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
    let mut memory_backends: Vec<i32> = settings
        .memory_backends
        .iter()
        .map(|backend| memory_backend(*backend) as i32)
        .collect();
    memory_backends.sort_unstable();
    memory_backends.dedup();
    let mut root_realizations: Vec<i32> = settings
        .root_realizations
        .iter()
        .map(|realization| root_realization(*realization) as i32)
        .collect();
    root_realizations.sort_unstable();
    root_realizations.dedup();
    Ok(facts::NodeInventory {
        version: Some(FACT_PLANE),
        node_id: identity.node_id().to_string(),
        instance_uid: identity.instance().to_string(),
        node_tag: identity.node_tag().to_string(),
        domain_id: settings.domain_id.clone(),
        inventory_revision: revision.max(1),
        catalog: Some(catalog.wire().clone()),
        allocatable: Some(wire_resource_vector(&allocatable)),
        capabilities: capabilities(engine, settings),
        beat_interval_secs,
        cpu: cpu_templates(engine, settings).map(|(current_template, qualified_templates)| {
            facts::NodeCpu {
                current_template,
                qualified_templates,
            }
        }),
        restore_formats: vec![facts::RestoreFormat {
            family: format.family,
            revision: format.revision,
        }],
        origins: origins(settings),
        memory_backends,
        withdrawn_memory_backends: Vec::new(),
        root_realizations,
        withdrawn_root_realizations: Vec::new(),
        agent_wires: settings.agent_wires.clone(),
        mount_providers: mount_providers(settings.mount_plane.as_deref())
            .into_iter()
            .map(|(name, max_mounts, _)| facts::MountProvider {
                name,
                max_mounts,
                withdrawn: false,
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
