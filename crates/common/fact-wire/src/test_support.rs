//! Builders of fact plane messages for the tests of this crate and the crates that consume it:
//! an inventory over the standard catalog, occupancy vectors, host sections and full reports
//! whose digests match.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, PoisonError, RwLock, RwLockWriteGuard};

use agentrun_identity::{InstanceId, NodeId, NodeTag, SandboxId, TenantId};
use agentrun_scheduling::{NodeKey, ResourceVector, standard_catalog};
use tokio::sync::mpsc;

use crate::common::v1::ContractVersion;
use crate::digest::{CanonicalRosterEntry, SetDigest, tenant_entry_hash, warm_entry_hash};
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

/// A node of a test: it serves every stream from the frames the test puts, and keeps what its
/// consumers ask. Put behind `NodeFactsServer`, it is the channel of a client in one process.
#[derive(Clone, Debug, Default)]
pub struct ScriptedNode {
    state: Arc<RwLock<Script>>,
}

#[derive(Debug, Default)]
struct Script {
    /// The streams taken: each is the way to its consumer, until the test cuts it.
    streams: Vec<Option<mpsc::Sender<Result<facts::NodeFact, tonic::Status>>>>,
    asked: Vec<facts::fact_request::Body>,
    sequence: u64,
    refuses: bool,
}

type Frames = tokio_stream::wrappers::ReceiverStream<Result<facts::NodeFact, tonic::Status>>;

#[tonic::async_trait]
impl facts::node_facts_server::NodeFacts for ScriptedNode {
    type SubscribeStream = Frames;

    async fn subscribe(
        &self,
        request: tonic::Request<tonic::Streaming<facts::FactRequest>>,
    ) -> Result<tonic::Response<Frames>, tonic::Status> {
        if self.script().refuses {
            return Err(tonic::Status::unavailable("the test refuses"));
        }
        let mut asked = request.into_inner();
        let first = asked.message().await?.and_then(|frame| frame.body);
        let (frames, stream) = mpsc::channel(64);
        {
            let mut state = self.script();
            state.asked.extend(first);
            state.streams.push(Some(frames));
        }
        let this = self.clone();
        tokio::spawn(async move {
            while let Ok(Some(frame)) = asked.message().await {
                this.script().asked.extend(frame.body);
            }
        });
        Ok(tonic::Response::new(Frames::new(stream)))
    }
}

impl ScriptedNode {
    fn script(&self) -> RwLockWriteGuard<'_, Script> {
        self.state.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// The channel of a client.
    pub fn channel(&self) -> facts::node_facts_server::NodeFactsServer<Self> {
        facts::node_facts_server::NodeFactsServer::new(self.clone())
    }

    /// Refuses or takes the calls from now on.
    pub fn refuse(&self, refuses: bool) {
        self.script().refuses = refuses;
    }

    /// The streams taken so far.
    pub fn streams(&self) -> usize {
        self.script().streams.len()
    }

    /// What the consumers asked, in order.
    pub fn asked(&self) -> Vec<facts::fact_request::Body> {
        self.script().asked.clone()
    }

    /// Ends the newest stream.
    pub fn cut(&self) {
        *self.script().streams.last_mut().unwrap() = None;
    }

    /// Sends a frame on the newest stream; whether its consumer still reads.
    pub async fn put(&self, payload: facts::node_fact::Payload) -> bool {
        let (sender, frame) = {
            let mut state = self.script();
            state.sequence += 1;
            let frame = facts::NodeFact {
                sequence: state.sequence,
                payload: Some(payload),
            };
            (state.streams.last().unwrap().clone(), frame)
        };
        match sender {
            Some(sender) => sender.send(Ok(frame)).await.is_ok(),
            None => false,
        }
    }
}

/// An entry of a roster as a test writes it.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub sandbox: SandboxId,
    pub state: u8,
    pub tenancy: u64,
    pub seq: u64,
}

impl Row {
    /// The execution its node states: another at each tenancy.
    pub fn execution(&self) -> [u8; 16] {
        (u128::from(self.tenancy) + 1).to_be_bytes()
    }

    fn canonical(&self) -> CanonicalRosterEntry {
        CanonicalRosterEntry {
            sandbox_key: self.sandbox.id(),
            tenant: self.sandbox.tenant(),
            execution: self.execution(),
            tenancy: self.tenancy,
            roster_seq: self.seq,
            state: self.state,
            expiry_bucket: 0,
            birth_tag: self.sandbox.tag(),
        }
    }
}

/// The roster a test's node holds: it states its changes as a node does.
#[derive(Clone, Debug)]
pub struct Roster {
    tag: NodeTag,
    rows: BTreeMap<u128, Row>,
    cursor: u64,
}

impl Roster {
    /// An empty roster of the node with `tag`.
    pub fn new(tag: NodeTag) -> Self {
        Roster {
            tag,
            rows: BTreeMap::new(),
            cursor: 0,
        }
    }

    fn delta(&self, from: u64, rows: Vec<Row>, removed: Vec<u128>) -> facts::RosterDelta {
        let mut digest = SetDigest::default();
        for row in self.rows.values() {
            digest.insert(row.canonical().hash());
        }
        let tenants: BTreeSet<TenantId> = self.rows.values().map(|r| r.sandbox.tenant()).collect();
        // A tenant's ordinal is its own number: the same on every frame of a stream.
        let ordinal = |of: TenantId| {
            let all = ["aaaaaaaa", "bbbbbbbb", "cccccccc", "dddddddd"];
            all.iter().position(|t| *t == of.as_str()).unwrap() as u32
        };
        facts::RosterDelta {
            from_seq: from,
            to_seq: self.cursor,
            reset: from == 0,
            upserts: rows
                .into_iter()
                .map(|row| facts::RosterEntry {
                    sandbox_key: row.sandbox.id().to_be_bytes().to_vec(),
                    tenant_ordinal: ordinal(row.sandbox.tenant()),
                    execution: row.execution().to_vec(),
                    state: i32::from(row.state),
                    expires_at_bucket: 0,
                    node_tag: if row.sandbox.tag() == self.tag {
                        String::new()
                    } else {
                        row.sandbox.tag().to_string()
                    },
                    tenancy: row.tenancy,
                    seq: row.seq,
                })
                .collect(),
            removed: removed
                .into_iter()
                .map(|key| key.to_be_bytes().to_vec())
                .collect(),
            tenants: tenants
                .into_iter()
                .map(|tenant| facts::TenantDictEntry {
                    ordinal: ordinal(tenant),
                    tenant_id: tenant.to_string(),
                })
                .collect(),
            count: digest.count,
            digest: digest.sum_bytes().to_vec(),
        }
    }

    /// The whole roster, as a new stream receives it.
    pub fn reset(&mut self) -> facts::node_fact::Payload {
        self.cursor += 1;
        let rows = self.rows.values().copied().collect();
        facts::node_fact::Payload::Roster(self.delta(0, rows, Vec::new()))
    }

    /// Puts rows and removes sandboxes; the frame that states it.
    pub fn change(&mut self, rows: &[Row], removed: &[SandboxId]) -> facts::node_fact::Payload {
        let from = self.cursor;
        self.cursor += 1;
        for row in rows {
            self.rows.insert(row.sandbox.id(), *row);
        }
        for sandbox in removed {
            self.rows.remove(&sandbox.id());
        }
        let removed = removed.iter().map(SandboxId::id).collect();
        facts::node_fact::Payload::Roster(self.delta(from, rows.to_vec(), removed))
    }
}
