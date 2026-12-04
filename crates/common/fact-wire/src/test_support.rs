//! Builders of fact plane messages for the tests of this crate and the crates that consume it:
//! an inventory over the standard catalog, occupancy vectors, host sections and full reports
//! whose digests match.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{InstanceId, NodeId, TenantId};
use agentrun_scheduling::{NodeKey, ResourceVector, standard_catalog};

use crate::common::v1::ContractVersion;
use crate::digest::{tenant_entry_hash, warm_entry_hash};
use crate::node::v1 as facts;

/// The ordinals of the standard catalog.
pub const SANDBOX: u32 = 0;
pub const VCPU: u32 = 1;
pub const MEMORY: u32 = 2;

pub fn incarnation(n: u8) -> InstanceId {
    InstanceId::parse(&format!("0190f5a87c3e7d4a9b2c1234567890{n:02x}")).unwrap()
}

pub fn key(node: &str, n: u8) -> NodeKey {
    NodeKey::new(NodeId::parse(node).unwrap(), incarnation(n))
}

pub fn tenant(index: usize) -> TenantId {
    TenantId::parse(["aaaaaaaa", "bbbbbbbb", "cccccccc", "dddddddd"][index]).unwrap()
}

pub fn wire_catalog() -> facts::ResourceCatalog {
    let descriptors = standard_catalog()
        .unwrap()
        .into_iter()
        .map(|descriptor| facts::ResourceDescriptor {
            name: descriptor.name.as_str().to_owned(),
            unit: match descriptor.unit {
                agentrun_scheduling::ResourceUnit::Millicores => facts::ResourceUnit::Millicores,
                agentrun_scheduling::ResourceUnit::Bytes => facts::ResourceUnit::Bytes,
                agentrun_scheduling::ResourceUnit::Count => facts::ResourceUnit::Count,
            } as i32,
            quantum: descriptor.quantum,
            capacity_family: descriptor.capacity_family,
            allocation: match descriptor.allocation {
                agentrun_scheduling::AllocationModel::DivisibleScalar => {
                    facts::AllocationModel::DivisibleScalar
                }
                agentrun_scheduling::AllocationModel::IntegralScalar => {
                    facts::AllocationModel::IntegralScalar
                }
            } as i32,
            accounting: match descriptor.accounting {
                agentrun_scheduling::AccountingPolicy::ReserveRequest => {
                    facts::AccountingPolicy::ReserveRequest
                }
                agentrun_scheduling::AccountingPolicy::ReserveLimit => {
                    facts::AccountingPolicy::ReserveLimit
                }
                agentrun_scheduling::AccountingPolicy::ReserveMax => {
                    facts::AccountingPolicy::ReserveMax
                }
            } as i32,
        })
        .collect();
    facts::ResourceCatalog {
        revision: 2,
        descriptors,
    }
}

/// An inventory of `node` at incarnation `n`: 100 sandboxes, 64 vCPUs, 256 units of memory.
pub fn inventory(node: &str, n: u8) -> facts::NodeInventory {
    facts::NodeInventory {
        version: Some(ContractVersion { major: 1, minor: 0 }),
        node_id: node.to_owned(),
        instance_uid: incarnation(n).to_string(),
        node_tag: "node0001".to_owned(),
        domain_id: String::new(),
        inventory_revision: 1,
        catalog: Some(wire_catalog()),
        allocatable: Some(facts::ResourceVector {
            entries: vec![
                facts::ResourceEntry {
                    name: "memory".to_owned(),
                    quantity: 256,
                },
                facts::ResourceEntry {
                    name: "sandbox".to_owned(),
                    quantity: 100,
                },
                facts::ResourceEntry {
                    name: "vcpu".to_owned(),
                    quantity: 64_000,
                },
            ],
        }),
        capabilities: vec!["virt.hardware".to_owned()],
        beat_interval_secs: 5,
        cpu: Some(facts::NodeCpu {
            current_template: "t2".to_owned(),
            qualified_templates: Vec::new(),
        }),
        restore_formats: Vec::new(),
        origins: vec!["s3-main".to_owned()],
        memory_backends: vec![facts::MemoryBackend::Device as i32],
        withdrawn_memory_backends: Vec::new(),
        root_realizations: vec![facts::RootRealization::Served as i32],
        withdrawn_root_realizations: Vec::new(),
        agent_wires: vec!["1.3".to_owned()],
        mount_providers: vec![facts::MountProvider {
            name: "fuse".to_owned(),
            max_mounts: 8,
            withdrawn: false,
        }],
        peer_endpoint_key: Vec::new(),
    }
}

/// An occupancy vector of `(ordinal, quantity)` pairs.
pub fn occupancy(entries: &[(u32, u64)]) -> facts::OccupancyVector {
    facts::OccupancyVector {
        entries: entries
            .iter()
            .map(|(ordinal, quantity)| facts::OccupancyEntry {
                catalog_ordinal: *ordinal,
                quantity: *quantity,
            })
            .collect(),
    }
}

/// The resource vector of `(ordinal, quantity)` pairs of the standard catalog.
pub fn held(entries: &[(u32, u64)]) -> ResourceVector {
    let names = ["sandbox", "vcpu", "memory", "disk", "native_network_slots"];
    let pairs: Vec<(&str, u64)> = entries
        .iter()
        .map(|(ordinal, quantity)| (names[*ordinal as usize], *quantity))
        .collect();
    ResourceVector::of(&pairs).unwrap()
}

/// The digest of a tenant map.
pub fn tenants_digest(tenants: &[(TenantId, ResourceVector)]) -> u64 {
    tenants.iter().fold(0u64, |sum, (tenant, held)| {
        sum.wrapping_add(tenant_entry_hash(
            tenant.as_str(),
            held.iter()
                .map(|(name, quantity)| (name.as_str(), quantity)),
        ))
    })
}

/// The digest of warm stock entries `(tenant, key, ready, creating, age)`.
pub fn warm_digest(entries: &[(&str, &str, u64, u64, Option<u64>)]) -> u64 {
    entries
        .iter()
        .fold(0u64, |sum, (tenant, key, ready, creating, age)| {
            sum.wrapping_add(warm_entry_hash(tenant, key, *ready, *creating, *age))
        })
}

/// A host section at normal pressure.
pub fn host(draining: bool) -> facts::HostState {
    facts::HostState {
        pressure: facts::Pressure::Normal as i32,
        host_memory: None,
        traffic_degraded: false,
        draining,
        drain_progress: if draining {
            facts::DrainProgress::Draining
        } else {
            facts::DrainProgress::Open
        } as i32,
    }
}

/// A tenant's ordinal, ID and held `(ordinal, quantity)` pairs.
pub type TenantHeld<'a> = (u32, TenantId, &'a [(u32, u64)]);

/// A full report: `committed` and `offered` totals and the tenants that hold them.
pub fn full_report(
    state_seq: u64,
    capacity_revision: u64,
    tenants: &[TenantHeld<'_>],
    offered: &[(u32, u64)],
) -> facts::StateReport {
    let mut committed = std::collections::BTreeMap::<u32, u64>::new();
    for (_, _, held) in tenants {
        for (ordinal, quantity) in *held {
            *committed.entry(*ordinal).or_insert(0) += quantity;
        }
    }
    let committed: Vec<(u32, u64)> = committed.into_iter().collect();
    let digest = tenants_digest(
        &tenants
            .iter()
            .map(|(_, tenant, entries)| (*tenant, self::held(entries)))
            .collect::<Vec<_>>(),
    );
    facts::StateReport {
        state_seq,
        base_seq: 0,
        beat_seq: state_seq,
        totals: Some(facts::StateTotals {
            capacity_revision,
            queue_revision: 1,
            committed: Some(occupancy(&committed)),
            offered: Some(occupancy(offered)),
            queued_tickets: 0,
            live_offers: 0,
        }),
        tenants: Some(facts::TenantSection {
            upserts: tenants
                .iter()
                .map(|(ordinal, _, held)| facts::TenantOccupancy {
                    tenant_ordinal: *ordinal,
                    held: Some(occupancy(held)),
                })
                .collect(),
            removed: Vec::new(),
            digest,
        }),
        host: Some(host(false)),
        tenant_dict: tenants
            .iter()
            .map(|(ordinal, tenant, _)| facts::TenantDictEntry {
                ordinal: *ordinal,
                tenant_id: tenant.to_string(),
            })
            .collect(),
        ..facts::StateReport::default()
    }
}
