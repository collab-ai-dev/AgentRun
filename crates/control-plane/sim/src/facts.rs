//! The facts a simulated node states, built as the fact plane carries them: its inventory over
//! the standard catalog, and state reports on each placement channel, a full report when the
//! channel opens or a reader asks again, and change reports after it, each section's digest
//! moved exactly as the reader checks it.

use std::collections::BTreeMap;

use agentrun_fact_wire::common::v1::ContractVersion;
use agentrun_fact_wire::digest::{tenant_entry_hash, warm_entry_hash};
use agentrun_fact_wire::node::v1 as facts;
use agentrun_identity::{NodeTag, TenantId};
use agentrun_scheduling::{
    AccountingPolicy, AllocationModel, NodeKey, ResourceUnit, ResourceVector, WarmKeyText,
    standard_catalog,
};
use snafu::ResultExt;

use crate::error::{Result, SchedulingSnafu};

/// The resource catalog as the wire carries it, with each name's ordinal.
#[derive(Clone, Debug, PartialEq)]
pub struct WireCatalog {
    wire: facts::ResourceCatalog,
    ordinals: BTreeMap<String, u32>,
}

impl WireCatalog {
    /// The standard catalog both ends build.
    pub fn standard() -> Result<Self> {
        let descriptors = standard_catalog().context(SchedulingSnafu {
            what: "the standard catalog",
        })?;
        let mut ordinals = BTreeMap::new();
        let mut wire = Vec::with_capacity(descriptors.len());
        for (ordinal, descriptor) in descriptors.into_iter().enumerate() {
            ordinals.insert(
                descriptor.name.as_str().to_owned(),
                u32::try_from(ordinal).unwrap_or(u32::MAX),
            );
            wire.push(facts::ResourceDescriptor {
                name: descriptor.name.as_str().to_owned(),
                unit: match descriptor.unit {
                    ResourceUnit::Millicores => facts::ResourceUnit::Millicores,
                    ResourceUnit::Bytes => facts::ResourceUnit::Bytes,
                    ResourceUnit::Count => facts::ResourceUnit::Count,
                } as i32,
                quantum: descriptor.quantum,
                capacity_family: descriptor.capacity_family,
                allocation: match descriptor.allocation {
                    AllocationModel::DivisibleScalar => facts::AllocationModel::DivisibleScalar,
                    AllocationModel::IntegralScalar => facts::AllocationModel::IntegralScalar,
                } as i32,
                accounting: match descriptor.accounting {
                    AccountingPolicy::ReserveRequest => facts::AccountingPolicy::ReserveRequest,
                    AccountingPolicy::ReserveLimit => facts::AccountingPolicy::ReserveLimit,
                    AccountingPolicy::ReserveMax => facts::AccountingPolicy::ReserveMax,
                } as i32,
            });
        }
        Ok(WireCatalog {
            wire: facts::ResourceCatalog {
                revision: 2,
                descriptors: wire,
            },
            ordinals,
        })
    }

    /// The catalog as the wire carries it.
    pub fn wire(&self) -> &facts::ResourceCatalog {
        &self.wire
    }

    /// An occupancy vector of `vector`, each resource by its ordinal, ascending; a name the
    /// catalog does not hold is left out.
    pub fn occupancy(&self, vector: &ResourceVector) -> facts::OccupancyVector {
        let mut entries: Vec<facts::OccupancyEntry> = vector
            .iter()
            .filter(|(_, quantity)| *quantity > 0)
            .filter_map(|(name, quantity)| {
                self.ordinals
                    .get(name.as_str())
                    .map(|ordinal| facts::OccupancyEntry {
                        catalog_ordinal: *ordinal,
                        quantity,
                    })
            })
            .collect();
        // An occupancy lists its ordinals ascending.
        entries.sort_by_key(|entry| entry.catalog_ordinal);
        facts::OccupancyVector { entries }
    }

    /// A resource vector as the wire carries it, by name.
    pub fn resources(vector: &ResourceVector) -> facts::ResourceVector {
        facts::ResourceVector {
            entries: vector
                .iter()
                .map(|(name, quantity)| facts::ResourceEntry {
                    name: name.as_str().to_owned(),
                    quantity,
                })
                .collect(),
        }
    }
}

/// What a node is: the traits its inventory states.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeTraits {
    /// The node and its incarnation.
    pub key: NodeKey,
    /// Its tag.
    pub tag: NodeTag,
    /// What it sells.
    pub allocatable: ResourceVector,
    /// Its beat, in seconds.
    pub beat_secs: u64,
}

/// The inventory a node opens each channel with.
pub fn inventory(traits: &NodeTraits, catalog: &WireCatalog) -> facts::NodeInventory {
    facts::NodeInventory {
        version: Some(ContractVersion { major: 1, minor: 0 }),
        node_id: traits.key.node_id.to_string(),
        instance_uid: traits.key.incarnation.to_string(),
        node_tag: traits.tag.to_string(),
        domain_id: String::new(),
        inventory_revision: 1,
        catalog: Some(catalog.wire().clone()),
        allocatable: Some(WireCatalog::resources(&traits.allocatable)),
        capabilities: vec!["virt.hardware".to_owned()],
        beat_interval_secs: u32::try_from(traits.beat_secs).unwrap_or(u32::MAX),
        cpu: Some(facts::NodeCpu {
            current_template: "sim".to_owned(),
            qualified_templates: Vec::new(),
        }),
        restore_formats: Vec::new(),
        origins: Vec::new(),
        memory_backends: Vec::new(),
        withdrawn_memory_backends: Vec::new(),
        root_realizations: Vec::new(),
        withdrawn_root_realizations: Vec::new(),
        agent_wires: Vec::new(),
        mount_providers: Vec::new(),
        peer_endpoint_key: Vec::new(),
    }
}

/// Warm stock of one tenant and key, as a node counts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WarmCount {
    /// Idle stock ready to take.
    pub ready: u64,
    /// Stock being built.
    pub creating: u64,
    /// The age of the oldest ready stock, in seconds.
    pub oldest_ready_age_secs: Option<u64>,
}

/// A node's state at one instant, as its ledger holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NodeReport {
    /// The capacity revision: it rises with every change of committed room.
    pub capacity_revision: u64,
    /// Room charged to sandboxes.
    pub committed: ResourceVector,
    /// Room held for live offers.
    pub offered: ResourceVector,
    /// What each tenant holds.
    pub tenants: BTreeMap<TenantId, ResourceVector>,
    /// Warm stock by tenant and key.
    pub warm: BTreeMap<(TenantId, WarmKeyText), WarmCount>,
    /// The node drains.
    pub draining: bool,
    /// Tickets queued.
    pub queued_tickets: u32,
    /// Offers live.
    pub live_offers: u32,
}

/// One placement channel's reporting at the node's end: the dictionaries it bound and the
/// state it last sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelReporter {
    state_seq: u64,
    tenant_ordinals: BTreeMap<TenantId, u32>,
    key_ordinals: BTreeMap<WarmKeyText, u32>,
    sent_tenants: BTreeMap<TenantId, ResourceVector>,
    sent_warm: BTreeMap<(TenantId, WarmKeyText), WarmCount>,
    sent_draining: Option<bool>,
}

fn tenant_hash(tenant: &TenantId, held: &ResourceVector) -> u64 {
    tenant_entry_hash(
        tenant.as_str(),
        held.iter()
            .map(|(name, quantity)| (name.as_str(), quantity)),
    )
}

fn warm_hash(tenant: &TenantId, key: &WarmKeyText, count: &WarmCount) -> u64 {
    warm_entry_hash(
        tenant.as_str(),
        key.as_str(),
        count.ready,
        count.creating,
        count.oldest_ready_age_secs,
    )
}

fn host(draining: bool) -> facts::HostState {
    facts::HostState {
        pressure: facts::Pressure::Normal as i32,
        host_memory: None,
        host_cpu: None,
        start_stocks: None,
        traffic_degraded: false,
        draining,
        drain_progress: if draining {
            facts::DrainProgress::Draining
        } else {
            facts::DrainProgress::Open
        } as i32,
    }
}

impl ChannelReporter {
    /// A reporter for a channel that opens now.
    pub fn new() -> Self {
        ChannelReporter::default()
    }

    /// The sequence of the last report sent.
    pub fn state_seq(&self) -> u64 {
        self.state_seq
    }

    fn tenant_ordinal(&mut self, tenant: TenantId, dict: &mut Vec<facts::TenantDictEntry>) -> u32 {
        if let Some(ordinal) = self.tenant_ordinals.get(&tenant) {
            return *ordinal;
        }
        let ordinal = u32::try_from(self.tenant_ordinals.len()).unwrap_or(u32::MAX);
        self.tenant_ordinals.insert(tenant, ordinal);
        dict.push(facts::TenantDictEntry {
            ordinal,
            tenant_id: tenant.to_string(),
        });
        ordinal
    }

    fn key_ordinal(&mut self, key: &WarmKeyText, dict: &mut Vec<facts::WarmKeyDictEntry>) -> u32 {
        if let Some(ordinal) = self.key_ordinals.get(key) {
            return *ordinal;
        }
        let ordinal = u32::try_from(self.key_ordinals.len()).unwrap_or(u32::MAX);
        self.key_ordinals.insert(key.clone(), ordinal);
        dict.push(facts::WarmKeyDictEntry {
            ordinal,
            key: key.as_str().to_owned(),
        });
        ordinal
    }

    fn totals(report: &NodeReport, catalog: &WireCatalog) -> facts::StateTotals {
        facts::StateTotals {
            capacity_revision: report.capacity_revision,
            queue_revision: 1,
            committed: Some(catalog.occupancy(&report.committed)),
            offered: Some(catalog.occupancy(&report.offered)),
            queued_tickets: report.queued_tickets,
            live_offers: report.live_offers,
        }
    }

    /// A full report: it replaces the reader's state and rebinds the warm key dictionary.
    pub fn full(&mut self, report: &NodeReport, catalog: &WireCatalog) -> facts::StateReport {
        self.state_seq += 1;
        self.key_ordinals.clear();
        let mut tenant_dict = Vec::new();
        let mut warm_keys = Vec::new();
        let mut digest = 0u64;
        let mut upserts = Vec::new();
        for (tenant, held) in report.tenants.iter().filter(|(_, held)| !held.is_zero()) {
            let ordinal = self.tenant_ordinal(*tenant, &mut tenant_dict);
            digest = digest.wrapping_add(tenant_hash(tenant, held));
            upserts.push(facts::TenantOccupancy {
                tenant_ordinal: ordinal,
                held: Some(catalog.occupancy(held)),
            });
        }
        let mut warm_digest = 0u64;
        let mut warm_upserts = Vec::new();
        for ((tenant, key), count) in &report.warm {
            let tenant_ordinal = self.tenant_ordinal(*tenant, &mut tenant_dict);
            let key_ordinal = self.key_ordinal(key, &mut warm_keys);
            warm_digest = warm_digest.wrapping_add(warm_hash(tenant, key, count));
            warm_upserts.push(facts::WarmStockEntry {
                tenant_ordinal,
                key_ordinal,
                ready: count.ready,
                creating: count.creating,
                oldest_ready_age_secs: count.oldest_ready_age_secs,
            });
        }
        self.sent_tenants = report
            .tenants
            .iter()
            .filter(|(_, held)| !held.is_zero())
            .map(|(tenant, held)| (*tenant, held.clone()))
            .collect();
        self.sent_warm = report.warm.clone();
        self.sent_draining = Some(report.draining);
        facts::StateReport {
            state_seq: self.state_seq,
            base_seq: 0,
            beat_seq: self.state_seq,
            totals: Some(Self::totals(report, catalog)),
            tenants: Some(facts::TenantSection {
                upserts,
                removed: Vec::new(),
                digest,
            }),
            host: Some(host(report.draining)),
            warm: Some(facts::WarmSection {
                upserts: warm_upserts,
                removed: Vec::new(),
                digest: warm_digest,
            }),
            tenant_dict,
            warm_keys,
            warm_keys_reset: true,
            ..facts::StateReport::default()
        }
    }

    /// A change report against the last report sent: totals whole, the tenants and warm stock
    /// that moved, the host section when the drain moved.
    pub fn change(&mut self, report: &NodeReport, catalog: &WireCatalog) -> facts::StateReport {
        let base_seq = self.state_seq;
        self.state_seq += 1;
        let mut tenant_dict = Vec::new();
        let mut warm_keys = Vec::new();

        let current: BTreeMap<TenantId, ResourceVector> = report
            .tenants
            .iter()
            .filter(|(_, held)| !held.is_zero())
            .map(|(tenant, held)| (*tenant, held.clone()))
            .collect();
        let mut upserts = Vec::new();
        let mut removed = Vec::new();
        for (tenant, held) in &current {
            if self.sent_tenants.get(tenant) != Some(held) {
                let ordinal = self.tenant_ordinal(*tenant, &mut tenant_dict);
                upserts.push(facts::TenantOccupancy {
                    tenant_ordinal: ordinal,
                    held: Some(catalog.occupancy(held)),
                });
            }
        }
        for tenant in self.sent_tenants.keys() {
            if !current.contains_key(tenant)
                && let Some(ordinal) = self.tenant_ordinals.get(tenant)
            {
                removed.push(*ordinal);
            }
        }
        let digest = current.iter().fold(0u64, |sum, (tenant, held)| {
            sum.wrapping_add(tenant_hash(tenant, held))
        });
        let tenants =
            (!upserts.is_empty() || !removed.is_empty()).then_some(facts::TenantSection {
                upserts,
                removed,
                digest,
            });
        self.sent_tenants = current;

        let mut warm_upserts = Vec::new();
        let mut warm_removed = Vec::new();
        for ((tenant, key), count) in &report.warm {
            if self.sent_warm.get(&(*tenant, key.clone())) != Some(count) {
                let tenant_ordinal = self.tenant_ordinal(*tenant, &mut tenant_dict);
                let key_ordinal = self.key_ordinal(key, &mut warm_keys);
                warm_upserts.push(facts::WarmStockEntry {
                    tenant_ordinal,
                    key_ordinal,
                    ready: count.ready,
                    creating: count.creating,
                    oldest_ready_age_secs: count.oldest_ready_age_secs,
                });
            }
        }
        for (tenant, key) in self.sent_warm.keys() {
            if !report.warm.contains_key(&(*tenant, key.clone()))
                && let (Some(tenant_ordinal), Some(key_ordinal)) =
                    (self.tenant_ordinals.get(tenant), self.key_ordinals.get(key))
            {
                warm_removed.push(facts::WarmStockRef {
                    tenant_ordinal: *tenant_ordinal,
                    key_ordinal: *key_ordinal,
                });
            }
        }
        let warm_digest = report
            .warm
            .iter()
            .fold(0u64, |sum, ((tenant, key), count)| {
                sum.wrapping_add(warm_hash(tenant, key, count))
            });
        let warm =
            (!warm_upserts.is_empty() || !warm_removed.is_empty()).then_some(facts::WarmSection {
                upserts: warm_upserts,
                removed: warm_removed,
                digest: warm_digest,
            });
        self.sent_warm = report.warm.clone();
        let host = (self.sent_draining != Some(report.draining)).then(|| host(report.draining));
        self.sent_draining = Some(report.draining);
        facts::StateReport {
            state_seq: self.state_seq,
            base_seq,
            beat_seq: self.state_seq,
            totals: Some(Self::totals(report, catalog)),
            tenants,
            host,
            warm,
            tenant_dict,
            warm_keys,
            warm_keys_reset: false,
            ..facts::StateReport::default()
        }
    }
}

#[cfg(test)]
#[path = "facts.test.rs"]
mod tests;
