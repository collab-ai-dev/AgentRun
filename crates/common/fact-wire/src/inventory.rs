//! A node's inventory as a consumer keeps it: checked against the node dialled, with its
//! catalog decoded once so every occupancy vector after it decodes by ordinal with no sort.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::FACT_PLANE;
use crate::node::v1 as facts;
use agentrun_identity::{InstanceId, NodeId, NodeTag};
use agentrun_scheduling::{
    AccountingPolicy, AllocationModel, DomainId, MountRoom, NodeKey, NodeKind, NodeSnapshot,
    PressureLevel, ResourceDescriptor, ResourceMeaning, ResourceName, ResourceUnit, ResourceVector,
    RestoreFormat,
};
use snafu::{ResultExt, ensure};

use crate::convert::{memory_backend_name, resource_vector, root_realization_name};
use crate::error::{FencedSnafu, IdentitySnafu, Result, SchedulingSnafu, malformed};

/// A node's resource catalog: its descriptors by ordinal, and the order of their names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    revision: u64,
    /// Names by ordinal.
    names: Vec<ResourceName>,
    /// For each ordinal, the rank of its name in name order.
    rank: Vec<usize>,
    /// The meanings, sorted by name.
    meanings: Vec<ResourceMeaning>,
}

fn unit(value: i32) -> Result<ResourceUnit> {
    match facts::ResourceUnit::try_from(value) {
        Ok(facts::ResourceUnit::Millicores) => Ok(ResourceUnit::Millicores),
        Ok(facts::ResourceUnit::Bytes) => Ok(ResourceUnit::Bytes),
        Ok(facts::ResourceUnit::Count) => Ok(ResourceUnit::Count),
        _ => malformed("resource descriptor", "an unknown unit"),
    }
}

fn allocation(value: i32) -> Result<AllocationModel> {
    match facts::AllocationModel::try_from(value) {
        Ok(facts::AllocationModel::DivisibleScalar) => Ok(AllocationModel::DivisibleScalar),
        Ok(facts::AllocationModel::IntegralScalar) => Ok(AllocationModel::IntegralScalar),
        _ => malformed("resource descriptor", "an unknown allocation model"),
    }
}

fn accounting(value: i32) -> Result<AccountingPolicy> {
    match facts::AccountingPolicy::try_from(value) {
        Ok(facts::AccountingPolicy::ReserveRequest) => Ok(AccountingPolicy::ReserveRequest),
        Ok(facts::AccountingPolicy::ReserveLimit) => Ok(AccountingPolicy::ReserveLimit),
        Ok(facts::AccountingPolicy::ReserveMax) => Ok(AccountingPolicy::ReserveMax),
        _ => malformed("resource descriptor", "an unknown accounting policy"),
    }
}

impl Catalog {
    /// Decodes a catalog: names unique, every enum known.
    pub fn decode(wire: Option<&facts::ResourceCatalog>) -> Result<Self> {
        let Some(wire) = wire else {
            return malformed("inventory", "no resource catalog");
        };
        let mut names = Vec::with_capacity(wire.descriptors.len());
        let mut meanings = Vec::with_capacity(wire.descriptors.len());
        for descriptor in &wire.descriptors {
            let decoded = ResourceDescriptor {
                name: ResourceName::parse(&descriptor.name).context(SchedulingSnafu)?,
                unit: unit(descriptor.unit)?,
                quantum: descriptor.quantum,
                capacity_family: descriptor.capacity_family.clone(),
                allocation: allocation(descriptor.allocation)?,
                accounting: accounting(descriptor.accounting)?,
            }
            .validate()
            .context(SchedulingSnafu)?;
            meanings.push(decoded.meaning().context(SchedulingSnafu)?);
            names.push(decoded.name);
        }
        let mut order: Vec<usize> = (0..names.len()).collect();
        order.sort_by(|left, right| names[*left].cmp(&names[*right]));
        if order
            .windows(2)
            .any(|pair| names[pair[0]] == names[pair[1]])
        {
            return malformed("resource catalog", "a resource named twice");
        }
        let mut rank = vec![0; names.len()];
        for (position, ordinal) in order.iter().enumerate() {
            rank[*ordinal] = position;
        }
        meanings.sort();
        Ok(Catalog {
            revision: wire.revision,
            names,
            rank,
            meanings,
        })
    }

    /// The catalog's revision.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// How many resources the catalog names.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Whether the catalog names no resource.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// The meanings, sorted by name.
    pub fn meanings(&self) -> &[ResourceMeaning] {
        &self.meanings
    }

    /// The name of an ordinal.
    pub fn name(&self, ordinal: u32) -> Result<&ResourceName> {
        match self.names.get(ordinal as usize) {
            Some(name) => Ok(name),
            None => malformed("occupancy", "an ordinal the catalog does not name"),
        }
    }

    /// Decodes an occupancy vector: entries by ascending ordinal, each known to the catalog.
    /// The vector comes out sorted by name with no sort, from each ordinal's rank.
    pub fn vector(&self, occupancy: Option<&facts::OccupancyVector>) -> Result<ResourceVector> {
        let Some(occupancy) = occupancy else {
            return Ok(ResourceVector::new());
        };
        let mut by_rank: Vec<Option<u64>> = vec![None; self.names.len()];
        let mut previous = None;
        for entry in &occupancy.entries {
            if previous.is_some_and(|previous| entry.catalog_ordinal <= previous) {
                return malformed("occupancy", "ordinals that do not ascend");
            }
            previous = Some(entry.catalog_ordinal);
            let Some(rank) = self.rank.get(entry.catalog_ordinal as usize) else {
                return malformed("occupancy", "an ordinal the catalog does not name");
            };
            by_rank[*rank] = Some(entry.quantity);
        }
        let mut order: Vec<usize> = vec![0; self.names.len()];
        for (ordinal, rank) in self.rank.iter().enumerate() {
            order[*rank] = ordinal;
        }
        let entries = by_rank
            .into_iter()
            .zip(order)
            .filter_map(|(quantity, ordinal)| {
                quantity.map(|quantity| (self.names[ordinal].clone(), quantity))
            })
            .collect();
        ResourceVector::from_sorted(entries).context(SchedulingSnafu)
    }
}

/// A live-mount provider in the inventory's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountProvider {
    /// The provider.
    pub name: String,
    /// The most mounts it holds.
    pub max_mounts: u32,
    /// Withdrawn while its process is down.
    pub withdrawn: bool,
}

/// A node's inventory, decoded and checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inventory {
    /// The node and incarnation.
    pub key: NodeKey,
    /// The node's tag.
    pub tag: NodeTag,
    /// Its placement domain.
    pub domain: DomainId,
    /// Its inventory revision.
    pub revision: u64,
    /// Its resource catalog.
    pub catalog: Catalog,
    /// What it sells.
    pub allocatable: ResourceVector,
    /// Its capabilities, sorted.
    pub capabilities: Vec<String>,
    /// Its kind, where its capabilities name exactly one.
    pub kind: Option<NodeKind>,
    /// Its beat, in milliseconds.
    pub beat_ms: u64,
    /// Its current CPU template and those it qualified, sorted.
    pub cpu_templates: Vec<String>,
    /// The restore formats it reads.
    pub restore_formats: Vec<RestoreFormat>,
    /// The origins it reads, sorted.
    pub origins: Vec<String>,
    /// Remote memory backends served now, sorted.
    pub memory_backends: Vec<String>,
    /// Remote memory backends withdrawn, sorted.
    pub withdrawn_memory_backends: Vec<String>,
    /// Root realizations served now, sorted.
    pub root_realizations: Vec<String>,
    /// Root realizations withdrawn, sorted.
    pub withdrawn_root_realizations: Vec<String>,
    /// The agent wire majors it restores, sorted.
    pub agent_wire_majors: Vec<u32>,
    /// Its live-mount providers, in the inventory's order.
    pub mount_providers: Vec<MountProvider>,
}

fn sorted_unique(items: impl IntoIterator<Item = String>) -> Vec<String> {
    items
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn names(values: &[i32], name: fn(i32) -> Result<&'static str>) -> Result<Vec<String>> {
    let names = values
        .iter()
        .map(|value| name(*value).map(str::to_owned))
        .collect::<Result<Vec<_>>>()?;
    Ok(sorted_unique(names))
}

impl Inventory {
    /// The node as its inventory alone states it: open, empty, with no holdings published. The
    /// reader of its reports states the rest.
    pub fn snapshot(&self) -> NodeSnapshot {
        let mut mounts: Vec<MountRoom> = self
            .mount_providers
            .iter()
            .map(|provider| MountRoom {
                provider: provider.name.clone(),
                max_mounts: provider.max_mounts,
                held: 0,
                withdrawn: provider.withdrawn,
            })
            .collect();
        mounts.sort_by(|left, right| left.provider.cmp(&right.provider));
        NodeSnapshot {
            key: self.key.clone(),
            domain: self.domain.clone(),
            kind: self.kind,
            tag: self.tag,
            live: true,
            placeable: true,
            operator_drain: false,
            capabilities: self.capabilities.clone(),
            cpu_templates: self.cpu_templates.clone(),
            restore_formats: self.restore_formats.clone(),
            origins: self.origins.clone(),
            memory_backends: self.memory_backends.clone(),
            withdrawn_memory_backends: self.withdrawn_memory_backends.clone(),
            root_realizations: self.root_realizations.clone(),
            withdrawn_root_realizations: self.withdrawn_root_realizations.clone(),
            agent_wire_majors: self.agent_wire_majors.clone(),
            mounts,
            catalog: self.catalog.meanings().to_vec(),
            allocatable: self.allocatable.clone(),
            free: self.allocatable.clone(),
            pressure: PressureLevel::Normal,
            traffic_degraded: false,
            holdings: None,
            holdings_revision: 0,
            images: BTreeMap::new(),
            capacity_revision: 0,
            host_memory: None,
            warm_stock: BTreeMap::new(),
            refusals: Arc::default(),
        }
    }

    /// Decodes an inventory; one of another node or incarnation than `expected` is refused.
    pub fn decode(wire: &facts::NodeInventory, expected: Option<&NodeKey>) -> Result<Self> {
        FACT_PLANE.admit(wire.version.as_ref())?;
        let key = NodeKey::new(
            NodeId::parse(&wire.node_id).context(IdentitySnafu {
                what: "inventory node",
            })?,
            InstanceId::parse(&wire.instance_uid).context(IdentitySnafu {
                what: "inventory incarnation",
            })?,
        );
        if let Some(expected) = expected {
            ensure!(*expected == key, FencedSnafu { what: "inventory" });
        }
        let domain = if wire.domain_id.is_empty() {
            DomainId::default_domain()
        } else {
            DomainId::parse(&wire.domain_id).context(SchedulingSnafu)?
        };
        if wire.beat_interval_secs == 0 {
            return malformed("inventory", "a beat interval of zero");
        }
        let capabilities = sorted_unique(wire.capabilities.iter().cloned());
        let kind = NodeKind::of_capabilities(capabilities.iter().map(String::as_str));
        let mut cpu_templates = Vec::new();
        if let Some(cpu) = &wire.cpu {
            if !cpu.current_template.is_empty() {
                cpu_templates.push(cpu.current_template.clone());
            }
            cpu_templates.extend(cpu.qualified_templates.iter().cloned());
        }
        let mut agent_wire_majors = wire
            .agent_wires
            .iter()
            .map(|text| {
                let major = text
                    .split_once('.')
                    .map_or(text.as_str(), |(major, _)| major);
                major.parse::<u32>().ok()
            })
            .collect::<Option<Vec<u32>>>()
            .map_or_else(
                || malformed("inventory", "an agent wire that is not major.minor"),
                Ok,
            )?;
        agent_wire_majors.sort_unstable();
        agent_wire_majors.dedup();
        let mut restore_formats: Vec<RestoreFormat> = wire
            .restore_formats
            .iter()
            .map(|format| RestoreFormat {
                family: format.family.clone(),
                revision: format.revision,
            })
            .collect();
        restore_formats.sort();
        restore_formats.dedup();
        let mount_providers: Vec<MountProvider> = wire
            .mount_providers
            .iter()
            .map(|provider| MountProvider {
                name: provider.name.clone(),
                max_mounts: provider.max_mounts,
                withdrawn: provider.withdrawn,
            })
            .collect();
        if sorted_unique(mount_providers.iter().map(|p| p.name.clone())).len()
            != mount_providers.len()
        {
            return malformed("inventory", "a mount provider named twice");
        }
        Ok(Inventory {
            key,
            tag: NodeTag::parse(&wire.node_tag).context(IdentitySnafu { what: "node tag" })?,
            domain,
            revision: wire.inventory_revision,
            catalog: Catalog::decode(wire.catalog.as_ref())?,
            allocatable: resource_vector(wire.allocatable.as_ref())?,
            capabilities,
            kind,
            beat_ms: u64::from(wire.beat_interval_secs) * 1_000,
            cpu_templates: sorted_unique(cpu_templates),
            restore_formats,
            origins: sorted_unique(wire.origins.iter().cloned()),
            memory_backends: names(&wire.memory_backends, memory_backend_name)?,
            withdrawn_memory_backends: names(&wire.withdrawn_memory_backends, memory_backend_name)?,
            root_realizations: names(&wire.root_realizations, root_realization_name)?,
            withdrawn_root_realizations: names(
                &wire.withdrawn_root_realizations,
                root_realization_name,
            )?,
            agent_wire_majors,
            mount_providers,
        })
    }
}

#[cfg(test)]
#[path = "inventory.test.rs"]
mod tests;
