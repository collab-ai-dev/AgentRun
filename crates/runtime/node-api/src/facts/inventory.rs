//! The node's inventory: its identity, catalog, what it sells, its capabilities and what it
//! restores. It moves only with the process: its revision is the engine's start.

use agentrun_fact_wire::FACT_PLANE;
use agentrun_fact_wire::convert::wire_resource_vector;
use agentrun_fact_wire::node::v1 as facts;
use agentrun_node::Engine;
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::error::{LaunchSnafu, Result};
use crate::facts::report::CatalogIndex;
use crate::settings::NodeApiSettings;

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
    let backend = engine.driver().capabilities().backend.as_str();
    let mut capabilities = settings.capabilities.clone();
    capabilities.push(format!("backend.{backend}"));
    capabilities.sort();
    capabilities.dedup();
    let beat_interval_secs =
        u32::try_from(settings.beat_interval.as_secs().max(1)).unwrap_or(u32::MAX);
    Ok(facts::NodeInventory {
        version: Some(FACT_PLANE),
        node_id: identity.node_id().to_string(),
        instance_uid: identity.instance().to_string(),
        node_tag: identity.node_tag().to_string(),
        domain_id: settings.domain_id.clone(),
        inventory_revision: revision.max(1),
        catalog: Some(catalog.wire().clone()),
        allocatable: Some(wire_resource_vector(&allocatable)),
        capabilities,
        beat_interval_secs,
        cpu: (!settings.cpu_template.is_empty()).then(|| facts::NodeCpu {
            current_template: settings.cpu_template.clone(),
            qualified_templates: Vec::new(),
        }),
        restore_formats: Vec::new(),
        origins: Vec::new(),
        memory_backends: Vec::new(),
        withdrawn_memory_backends: Vec::new(),
        root_realizations: vec![facts::RootRealization::Assembled as i32],
        withdrawn_root_realizations: Vec::new(),
        agent_wires: settings.agent_wires.clone(),
        mount_providers: Vec::new(),
        peer_endpoint_key: Vec::new(),
    })
}
