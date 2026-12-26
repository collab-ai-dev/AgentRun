//! A node's inventory as a consumer keeps it: checked against the node dialled, with its
//! catalog decoded once so every occupancy vector after it decodes by ordinal with no sort.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::FACT_PLANE;
use crate::alike::{CATALOGS, TRAITS};
use crate::node::v1 as facts;
use agentrun_identity::{InstanceId, NodeId, NodeTag};
use agentrun_scheduling::{
    AccountingPolicy, AllocationModel, DomainId, MountProvider, NodeKey, NodeKind, NodeSnapshot,
    NodeTraits, ResourceDescriptor, ResourceMeaning, ResourceName, ResourceUnit, ResourceVector,
    RestoreFormat,
};
use snafu::{ResultExt, ensure};

use crate::convert::{memory_backend_name, resource_vector, root_realization_name};
use crate::error::{FencedSnafu, IdentitySnafu, Result, SchedulingSnafu, malformed};
use crate::held::{Held, Row};
use crate::limits;

/// A node's resource catalog: its descriptors by ordinal, and the order of their names.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Catalog {
    revision: u64,
    /// Names by ordinal.
    names: Vec<ResourceName>,
    /// For each ordinal, the rank of its name in name order.
    rank: Vec<usize>,
    /// The names in name order.
    columns: Arc<[ResourceName]>,
}

impl AsRef<Catalog> for Catalog {
    fn as_ref(&self) -> &Catalog {
        self
    }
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
    /// Decodes a catalog and the meanings of its resources, sorted by name: names unique, every
    /// enum known.
    pub fn decode(wire: Option<&facts::ResourceCatalog>) -> Result<(Self, Vec<ResourceMeaning>)> {
        let Some(wire) = wire else {
            return malformed("inventory", "no resource catalog");
        };
        limits::within(
            "resource catalog",
            wire.descriptors.len(),
            limits::RESOURCES,
        )?;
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
        let catalog = Catalog {
            revision: wire.revision,
            columns: order.iter().map(|at| names[*at].clone()).collect(),
            names,
            rank,
        };
        Ok((catalog, meanings))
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

    /// The name of an ordinal.
    pub fn name(&self, ordinal: u32) -> Result<&ResourceName> {
        match self.names.get(ordinal as usize) {
            Some(name) => Ok(name),
            None => malformed("occupancy", "an ordinal the catalog does not name"),
        }
    }

    /// The names in name order: what the quantities of a [`Held`](crate::Held) are of.
    pub fn columns(&self) -> &Arc<[ResourceName]> {
        &self.columns
    }

    /// Decodes an occupancy vector into its row: entries by ascending ordinal, each known to the
    /// catalog. Building one asks for no memory where it packs.
    pub(crate) fn row(&self, occupancy: Option<&facts::OccupancyVector>) -> Result<Row> {
        let mut in_place = [0u64; 8];
        let mut more = Vec::new();
        let by_rank = match in_place.get_mut(..self.names.len()) {
            Some(row) => row,
            None => {
                more.resize(self.names.len(), 0);
                more.as_mut_slice()
            }
        };
        let mut previous = None;
        for entry in occupancy.iter().flat_map(|of| &of.entries) {
            if previous.is_some_and(|previous| entry.catalog_ordinal <= previous) {
                return malformed("occupancy", "ordinals that do not ascend");
            }
            previous = Some(entry.catalog_ordinal);
            let Some(rank) = self.rank.get(entry.catalog_ordinal as usize) else {
                return malformed("occupancy", "an ordinal the catalog does not name");
            };
            by_rank[*rank] = entry.quantity;
        }
        Ok(Row::of(by_rank))
    }

    /// Decodes an occupancy vector: entries by ascending ordinal, each known to the catalog.
    pub fn vector(&self, occupancy: Option<&facts::OccupancyVector>) -> Result<ResourceVector> {
        let row = self.row(occupancy)?;
        Held::new(&self.columns, &row).to_vector()
    }
}

/// A node's inventory, decoded and checked. What nodes state alike is one copy for all of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inventory {
    /// The node and incarnation.
    pub key: NodeKey,
    /// The node's tag.
    pub tag: NodeTag,
    /// Its inventory revision.
    pub revision: u64,
    /// Its resource catalog.
    pub catalog: Arc<Catalog>,
    /// What it sells.
    pub allocatable: ResourceVector,
    /// Its beat, in milliseconds.
    pub beat_ms: u64,
    /// What it states of itself.
    pub traits: Arc<NodeTraits>,
    /// For each provider of its traits, its place in the inventory: reports count the mounts in
    /// that order.
    counted_at: Vec<usize>,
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

/// Refuses an inventory that states more than a node may.
fn check_limits(wire: &facts::NodeInventory) -> Result<()> {
    limits::names(
        "capabilities",
        wire.capabilities.iter().map(String::as_str),
        limits::CAPABILITIES,
    )?;
    if let Some(cpu) = &wire.cpu {
        limits::names(
            "CPU templates",
            cpu.qualified_templates.iter().map(String::as_str),
            limits::CPU_TEMPLATES,
        )?;
        limits::within(
            "current CPU template",
            cpu.current_template.len(),
            limits::NAME_BYTES,
        )?;
    }
    limits::names(
        "restore formats",
        wire.restore_formats
            .iter()
            .map(|format| format.family.as_str()),
        limits::RESTORE_FORMATS,
    )?;
    limits::within("agent wires", wire.agent_wires.len(), limits::AGENT_WIRES)?;
    limits::names(
        "mount providers",
        wire.mount_providers
            .iter()
            .map(|provider| provider.name.as_str()),
        limits::MOUNT_PROVIDERS,
    )?;
    limits::names(
        "origins",
        wire.origins.iter().map(String::as_str),
        limits::ORIGINS,
    )
}

impl Inventory {
    /// The node as its inventory alone states it: open, empty, with no holdings published. The
    /// reader of its reports states the rest.
    pub fn snapshot(&self) -> NodeSnapshot {
        NodeSnapshot::open(
            self.key.clone(),
            self.tag,
            Arc::clone(&self.traits),
            self.allocatable.clone(),
        )
    }

    /// The mounts each provider of the node's traits holds, of the `counts` a report states.
    pub fn mounts_held(&self, counts: &[u32]) -> Vec<u32> {
        if counts.is_empty() {
            return Vec::new();
        }
        self.counted_at
            .iter()
            .map(|place| counts.get(*place).copied().unwrap_or(0))
            .collect()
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
        check_limits(wire)?;
        let capabilities = sorted_unique(wire.capabilities.iter().cloned());
        let kind = NodeKind::of_capabilities(capabilities.iter().map(String::as_str));
        // Without either, no restore is ever sent to the node, and nothing says why.
        let Some(cpu) = &wire.cpu else {
            return malformed("inventory", "no CPU part");
        };
        if cpu.current_template.is_empty() {
            return malformed("inventory", "a CPU part with no current template");
        }
        let mut cpu_templates = vec![cpu.current_template.clone()];
        cpu_templates.extend(cpu.qualified_templates.iter().cloned());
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
        let provider = |at: &usize| &wire.mount_providers[*at];
        let mut counted_at: Vec<usize> = (0..wire.mount_providers.len()).collect();
        counted_at.sort_by(|left, right| provider(left).name.cmp(&provider(right).name));
        if counted_at
            .windows(2)
            .any(|pair| provider(&pair[0]).name == provider(&pair[1]).name)
        {
            return malformed("inventory", "a mount provider named twice");
        }
        let mounts = counted_at
            .iter()
            .map(provider)
            .map(|provider| MountProvider {
                name: provider.name.clone(),
                max_mounts: provider.max_mounts,
                withdrawn: provider.withdrawn,
            })
            .collect();
        let (catalog, meanings) = Catalog::decode(wire.catalog.as_ref())?;
        let allocatable = resource_vector(wire.allocatable.as_ref())?;
        if allocatable
            .iter()
            .any(|(name, _)| catalog.columns().binary_search(name).is_err())
        {
            return malformed(
                "inventory",
                "a resource it sells that its catalog does not name",
            );
        }
        let memory_backends = names(&wire.memory_backends, memory_backend_name)?;
        let withdrawn_memory_backends =
            names(&wire.withdrawn_memory_backends, memory_backend_name)?;
        if memory_backends
            .iter()
            .any(|name| withdrawn_memory_backends.contains(name))
        {
            return malformed("inventory", "a memory backend both served and withdrawn");
        }
        let root_realizations = names(&wire.root_realizations, root_realization_name)?;
        let withdrawn_root_realizations =
            names(&wire.withdrawn_root_realizations, root_realization_name)?;
        if root_realizations
            .iter()
            .any(|name| withdrawn_root_realizations.contains(name))
        {
            return malformed("inventory", "a root realization both served and withdrawn");
        }
        let traits = NodeTraits {
            domain,
            kind,
            capabilities,
            cpu_templates: sorted_unique(cpu_templates),
            restore_formats,
            origins: sorted_unique(wire.origins.iter().cloned()),
            memory_backends,
            withdrawn_memory_backends,
            root_realizations,
            withdrawn_root_realizations,
            agent_wire_majors,
            mounts,
            catalog: meanings,
        };
        Ok(Inventory {
            key,
            tag: NodeTag::parse(&wire.node_tag).context(IdentitySnafu { what: "node tag" })?,
            revision: wire.inventory_revision,
            catalog: CATALOGS.share(catalog),
            allocatable,
            beat_ms: u64::from(wire.beat_interval_secs) * 1_000,
            traits: TRAITS.share(traits),
            counted_at,
        })
    }
}

#[cfg(test)]
#[path = "inventory.test.rs"]
mod tests;
