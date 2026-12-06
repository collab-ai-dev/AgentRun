//! The node view of a scheduler replica: every admitted node's facts, which nodes are live, and
//! the totals fairness divides by, kept in place as facts arrive.
//!
//! A node is **live** while it is in the membership, its stream has delivered its opening frames,
//! and its channel delivered a frame within its silent beats; a silent node holds nothing and
//! adds nothing. The view keeps the capacity of live nodes, the headroom of live nodes that are
//! not draining, and each tenant's usage over live nodes, moving them by what each fact changes:
//! a report moves only the tenants it names. [`NodeView::rebuild_totals`] computes the same totals
//! from scratch; the two are always equal.
//!
//! Each node's [`NodeSnapshot`] is a shared handle rebuilt only when the node changed, so a round
//! takes the node list without copying what did not move.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use agentrun_identity::TenantId;
use agentrun_scheduling::{
    DomainId, MountRoom, NodeKey, NodeSnapshot, RefusalMemory, ResourceVector, SANDBOX, UnixMs,
    WarmKeyText,
};

use snafu::ResultExt;

use crate::error::{FactsSnafu, Result};
use agentrun_fact_wire::{Changes, FactConsumer, FactEvent, FactPayload, Inventory, NodeState};

/// The totals fairness divides by, over live nodes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveTotals {
    /// The allocatable of live nodes.
    pub capacity: ResourceVector,
    /// The free room of live nodes that are not draining.
    pub headroom: ResourceVector,
    /// What each tenant holds on live nodes.
    pub usage: BTreeMap<TenantId, ResourceVector>,
}

impl LiveTotals {
    /// What each tenant holds and how many sandboxes it runs, as the fairness observes them.
    pub fn observed(&self) -> BTreeMap<TenantId, (ResourceVector, u32)> {
        self.usage
            .iter()
            .map(|(tenant, usage)| {
                let running = u32::try_from(usage.get(SANDBOX)).unwrap_or(u32::MAX);
                (*tenant, (usage.clone(), running))
            })
            .collect()
    }
}

fn strip(vector: ResourceVector) -> ResourceVector {
    if vector.iter().all(|(_, quantity)| quantity > 0) {
        return vector;
    }
    let entries = vector
        .iter()
        .filter(|(_, quantity)| *quantity > 0)
        .map(|(name, quantity)| (name.clone(), quantity))
        .collect();
    ResourceVector::from_sorted(entries).unwrap_or(vector)
}

fn add(sum: &mut ResourceVector, more: &ResourceVector) {
    let added = sum.checked_add(more).unwrap_or_else(|_| sum.clone());
    *sum = strip(added);
}

fn sub(sum: &mut ResourceVector, less: &ResourceVector) {
    *sum = strip(sum.saturating_sub(less));
}

fn add_usage(
    usage: &mut BTreeMap<TenantId, ResourceVector>,
    tenant: TenantId,
    held: &ResourceVector,
) {
    if held.is_zero() {
        return;
    }
    add(usage.entry(tenant).or_default(), held);
}

fn sub_usage(
    usage: &mut BTreeMap<TenantId, ResourceVector>,
    tenant: TenantId,
    held: &ResourceVector,
) {
    if let Some(sum) = usage.get_mut(&tenant) {
        sub(sum, held);
        if sum.is_empty() {
            usage.remove(&tenant);
        }
    }
}

/// What a node adds to the totals besides its tenants.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Scalars {
    capacity: ResourceVector,
    headroom: ResourceVector,
}

/// One node of the view.
#[derive(Clone, Debug)]
struct NodeEntry {
    facts: FactConsumer,
    last_frame: UnixMs,
    live: bool,
    gap_since: Option<UnixMs>,
    refusals: RefusalMemory,
    snapshot: Option<Arc<NodeSnapshot>>,
}

/// What applying a fact did.
#[derive(Clone, Debug, PartialEq)]
pub enum Applied {
    /// The fact applied.
    Applied(FactEvent),
    /// The node's incarnation is not in the membership: the fact was dropped.
    NotMember,
    /// The view holds no channel to the node: the fact was dropped.
    NotAttached,
}

/// The node view.
#[derive(Clone, Debug)]
pub struct NodeView {
    domain: DomainId,
    silent_beats: u64,
    membership: BTreeSet<NodeKey>,
    nodes: BTreeMap<NodeKey, NodeEntry>,
    totals: LiveTotals,
}

impl NodeView {
    /// An empty view of `domain`'s nodes; a node is silent after `silent_beats` beats.
    pub fn new(domain: DomainId, silent_beats: u32) -> Self {
        NodeView {
            domain,
            silent_beats: u64::from(silent_beats.max(1)),
            membership: BTreeSet::new(),
            nodes: BTreeMap::new(),
            totals: LiveTotals::default(),
        }
    }

    /// The domain the view's totals count.
    pub fn domain(&self) -> &DomainId {
        &self.domain
    }

    /// The membership: the admitted `(node, incarnation)` set.
    pub fn membership(&self) -> &BTreeSet<NodeKey> {
        &self.membership
    }

    /// The live totals, kept in place.
    pub fn totals(&self) -> &LiveTotals {
        &self.totals
    }

    /// The nodes the view holds a channel to.
    pub fn attached(&self) -> impl Iterator<Item = &NodeKey> {
        self.nodes.keys()
    }

    /// Replaces the membership; attached nodes that left it are detached and returned.
    pub fn set_membership(&mut self, membership: BTreeSet<NodeKey>) -> Vec<NodeKey> {
        let gone: Vec<NodeKey> = self
            .nodes
            .keys()
            .filter(|key| !membership.contains(*key))
            .cloned()
            .collect();
        self.membership = membership;
        for key in &gone {
            self.detach(key);
        }
        gone
    }

    /// Starts a node's facts over for a new channel: its last state stays out until the
    /// channel's opening frames arrive.
    pub fn attach(&mut self, key: NodeKey, now: UnixMs) {
        self.detach(&key);
        self.nodes.insert(
            key.clone(),
            NodeEntry {
                facts: FactConsumer::new(key, false),
                last_frame: now,
                live: false,
                gap_since: None,
                refusals: RefusalMemory::new(),
                snapshot: None,
            },
        );
    }

    /// Drops every fact of a node: a lost channel drops the node's state at once.
    pub fn detach(&mut self, key: &NodeKey) -> bool {
        let Some(entry) = self.nodes.get(key) else {
            return false;
        };
        if entry.live {
            self.withdraw(key);
        }
        self.nodes.remove(key).is_some()
    }

    /// Records a frame of any kind from the node at `now`: it keeps the node live.
    pub fn heard(&mut self, key: &NodeKey, now: UnixMs) {
        if let Some(entry) = self.nodes.get_mut(key) {
            entry.last_frame = entry.last_frame.max(now);
        }
        self.refresh_node(key, now);
    }

    /// Applies one fact payload of a node's channel at `now`.
    pub fn apply(&mut self, key: &NodeKey, payload: &FactPayload, now: UnixMs) -> Result<Applied> {
        if !self.membership.contains(key) {
            return Ok(Applied::NotMember);
        }
        let Some(entry) = self.nodes.get_mut(key) else {
            return Ok(Applied::NotAttached);
        };
        entry.last_frame = entry.last_frame.max(now);
        let was_live = entry.live;
        let before = was_live.then(|| self.scalars(key)).flatten();
        let before_tenants: Option<BTreeMap<TenantId, ResourceVector>> = match payload {
            FactPayload::Inventory(_) if was_live => Some(self.tenant_map(key)),
            _ => None,
        };
        let Some(entry) = self.nodes.get_mut(key) else {
            return Ok(Applied::NotAttached);
        };
        let event = entry.facts.apply(payload).context(FactsSnafu)?;
        entry.snapshot = None;
        match &event {
            FactEvent::Inventory { .. } => {
                // Every inventory the view applies clears the node's refusal memory.
                entry.refusals.clear();
                entry.gap_since = None;
            }
            FactEvent::State(_) => entry.gap_since = None,
            FactEvent::Gap(_) => {
                entry.gap_since.get_or_insert(now);
            }
            FactEvent::Roster(_) => {}
        }
        let now_live = self.compute_live(key, now);
        match (was_live, now_live) {
            (true, true) => {
                let after = self.scalars(key).unwrap_or_default();
                let before = before.unwrap_or_default();
                if before != after {
                    sub(&mut self.totals.capacity, &before.capacity);
                    add(&mut self.totals.capacity, &after.capacity);
                    sub(&mut self.totals.headroom, &before.headroom);
                    add(&mut self.totals.headroom, &after.headroom);
                }
                match (&event, before_tenants) {
                    (FactEvent::State(changes), _) => self.move_tenants(key, changes),
                    (_, Some(before_tenants)) => {
                        for (tenant, held) in &before_tenants {
                            sub_usage(&mut self.totals.usage, *tenant, held);
                        }
                        for (tenant, held) in self.tenant_map(key) {
                            add_usage(&mut self.totals.usage, tenant, &held);
                        }
                    }
                    _ => {}
                }
            }
            (true, false) => {
                // The node left the totals by this fact: take out what it held before.
                let before = before.unwrap_or_default();
                sub(&mut self.totals.capacity, &before.capacity);
                sub(&mut self.totals.headroom, &before.headroom);
                let held_before = match (&event, before_tenants) {
                    (FactEvent::State(changes), _) => self.tenants_before(key, changes),
                    (_, Some(before_tenants)) => before_tenants,
                    _ => self.tenant_map(key),
                };
                for (tenant, held) in &held_before {
                    sub_usage(&mut self.totals.usage, *tenant, held);
                }
                self.set_live(key, false);
            }
            (false, true) => {
                self.set_live(key, true);
                self.contribute(key);
            }
            (false, false) => {}
        }
        Ok(Applied::Applied(event))
    }

    fn set_live(&mut self, key: &NodeKey, live: bool) {
        if let Some(entry) = self.nodes.get_mut(key) {
            entry.live = live;
            entry.snapshot = None;
        }
    }

    fn move_tenants(&mut self, key: &NodeKey, changes: &Changes) {
        let Some(entry) = self.nodes.get(key) else {
            return;
        };
        let mut after = Vec::with_capacity(changes.tenants.len());
        for tenant in changes.tenants.keys() {
            after.push((
                *tenant,
                entry
                    .facts
                    .state()
                    .tenant(tenant)
                    .cloned()
                    .unwrap_or_default(),
            ));
        }
        for (tenant, held) in &changes.tenants {
            sub_usage(&mut self.totals.usage, *tenant, held);
        }
        for (tenant, held) in &after {
            add_usage(&mut self.totals.usage, *tenant, held);
        }
    }

    fn tenants_before(
        &self,
        key: &NodeKey,
        changes: &Changes,
    ) -> BTreeMap<TenantId, ResourceVector> {
        let mut before = self.tenant_map(key);
        for (tenant, held) in &changes.tenants {
            before.insert(*tenant, held.clone());
        }
        before
    }

    fn tenant_map(&self, key: &NodeKey) -> BTreeMap<TenantId, ResourceVector> {
        self.nodes.get(key).map_or_else(BTreeMap::new, |entry| {
            entry
                .facts
                .state()
                .tenants()
                .map(|(tenant, held)| (*tenant, held.clone()))
                .collect()
        })
    }

    fn scalars(&self, key: &NodeKey) -> Option<Scalars> {
        let entry = self.nodes.get(key)?;
        Some(scalars_of(&entry.facts))
    }

    fn contribute(&mut self, key: &NodeKey) {
        let Some(scalars) = self.scalars(key) else {
            return;
        };
        add(&mut self.totals.capacity, &scalars.capacity);
        add(&mut self.totals.headroom, &scalars.headroom);
        for (tenant, held) in self.tenant_map(key) {
            add_usage(&mut self.totals.usage, tenant, &held);
        }
    }

    fn withdraw(&mut self, key: &NodeKey) {
        let Some(scalars) = self.scalars(key) else {
            return;
        };
        sub(&mut self.totals.capacity, &scalars.capacity);
        sub(&mut self.totals.headroom, &scalars.headroom);
        for (tenant, held) in self.tenant_map(key) {
            sub_usage(&mut self.totals.usage, tenant, &held);
        }
        self.set_live(key, false);
    }

    fn compute_live(&self, key: &NodeKey, now: UnixMs) -> bool {
        let Some(entry) = self.nodes.get(key) else {
            return false;
        };
        let Some(inventory) = entry.facts.inventory() else {
            return false;
        };
        self.membership.contains(key)
            && inventory.domain == self.domain
            && entry.facts.is_open()
            && now.since(entry.last_frame) < self.silent_beats.saturating_mul(inventory.beat_ms)
    }

    fn refresh_node(&mut self, key: &NodeKey, now: UnixMs) {
        let Some(entry) = self.nodes.get(key) else {
            return;
        };
        let was_live = entry.live;
        let now_live = self.compute_live(key, now);
        match (was_live, now_live) {
            (true, false) => self.withdraw(key),
            (false, true) => {
                self.set_live(key, true);
                self.contribute(key);
            }
            _ => {}
        }
    }

    /// Moves every node's liveness to `now`: a node silent past its beats leaves the totals.
    pub fn refresh(&mut self, now: UnixMs) {
        let keys: Vec<NodeKey> = self.nodes.keys().cloned().collect();
        for key in keys {
            self.refresh_node(&key, now);
        }
    }

    /// Whether a node is live.
    pub fn is_live(&self, key: &NodeKey) -> bool {
        self.nodes.get(key).is_some_and(|entry| entry.live)
    }

    /// When a node's channel last delivered a frame.
    pub fn last_frame(&self, key: &NodeKey) -> Option<UnixMs> {
        self.nodes.get(key).map(|entry| entry.last_frame)
    }

    /// Since when a node's state has a gap no full report closed.
    pub fn gap_since(&self, key: &NodeKey) -> Option<UnixMs> {
        self.nodes.get(key).and_then(|entry| entry.gap_since)
    }

    /// A node's beat, from its inventory.
    pub fn beat_ms(&self, key: &NodeKey) -> Option<u64> {
        self.inventory(key).map(|inventory| inventory.beat_ms)
    }

    /// A node's inventory.
    pub fn inventory(&self, key: &NodeKey) -> Option<&Arc<Inventory>> {
        self.nodes
            .get(key)
            .and_then(|entry| entry.facts.inventory())
    }

    /// A node's applied state.
    pub fn state(&self, key: &NodeKey) -> Option<&NodeState> {
        self.nodes.get(key).map(|entry| entry.facts.state())
    }

    /// A node's refusal memory.
    pub fn refusals(&self, key: &NodeKey) -> Option<&RefusalMemory> {
        self.nodes.get(key).map(|entry| &entry.refusals)
    }

    /// A node's refusal memory, to remember a refusal.
    pub fn refusals_mut(&mut self, key: &NodeKey) -> Option<&mut RefusalMemory> {
        self.nodes.get_mut(key).map(|entry| &mut entry.refusals)
    }

    /// The provider inventory each opened node's facts last stated: the replica's index of who
    /// holds what for peer discovery, of at most [`MAX_RANGE_PROVIDERS`] providers.
    pub fn range_inventories(&self) -> Vec<RangeInventory> {
        self.nodes
            .iter()
            .filter(|(_, entry)| entry.facts.is_open())
            .filter_map(|(key, entry)| {
                let inventory = entry.facts.state().range_provider()?.inventory.as_ref()?;
                let digests = |list: &[Vec<u8>]| -> std::collections::BTreeSet<[u8; 32]> {
                    list.iter()
                        .filter_map(|digest| <[u8; 32]>::try_from(digest.as_slice()).ok())
                        .collect()
                };
                Some(RangeInventory {
                    key: key.clone(),
                    manifests: digests(&inventory.manifest_digests),
                    roots: digests(&inventory.root_manifests),
                    documents: digests(&inventory.document_digests),
                    bindings: inventory
                        .artifact_bindings
                        .iter()
                        .filter_map(|(artifact, manifest)| {
                            Some((artifact.clone(), hex32(manifest)?))
                        })
                        .collect(),
                    read_permits: inventory.available_read_permits,
                    buffer_bytes: inventory.available_buffer_bytes,
                    draining: inventory.draining,
                    generation: inventory.generation,
                    sequence: inventory.sequence,
                    valid_until_ms: inventory
                        .sampled_at_ms
                        .saturating_add(i64::from(inventory.valid_for_secs.min(120)) * 1000),
                })
            })
            .take(MAX_RANGE_PROVIDERS)
            .collect()
    }

    /// Prunes every node's expired refusals: at the start of every admission turn.
    pub fn prune_refusals(&mut self, now: UnixMs) {
        for entry in self.nodes.values_mut() {
            entry.refusals.prune(now);
        }
    }

    /// The node list of a round: every node whose stream has opened, as shared handles; only
    /// the nodes that changed are rebuilt.
    pub fn nodes(&mut self) -> Vec<Arc<NodeSnapshot>> {
        let mut list = Vec::with_capacity(self.nodes.len());
        for entry in self.nodes.values_mut() {
            if !entry.facts.is_open() {
                continue;
            }
            let snapshot = match &entry.snapshot {
                Some(snapshot) => Arc::clone(snapshot),
                None => {
                    let Some(snapshot) = build_snapshot(entry) else {
                        continue;
                    };
                    let snapshot = Arc::new(snapshot);
                    entry.snapshot = Some(Arc::clone(&snapshot));
                    snapshot
                }
            };
            list.push(snapshot);
        }
        list
    }

    /// The node list built whole, with no shared handle: what [`NodeView::nodes`] must equal.
    pub fn nodes_rebuilt(&self) -> Vec<NodeSnapshot> {
        self.nodes
            .values()
            .filter(|entry| entry.facts.is_open())
            .filter_map(build_snapshot)
            .collect()
    }

    /// The totals computed from scratch over the live nodes.
    pub fn rebuild_totals(&self) -> LiveTotals {
        let mut totals = LiveTotals::default();
        for entry in self.nodes.values().filter(|entry| entry.live) {
            let scalars = scalars_of(&entry.facts);
            add(&mut totals.capacity, &scalars.capacity);
            add(&mut totals.headroom, &scalars.headroom);
            for (tenant, held) in entry.facts.state().tenants() {
                add_usage(&mut totals.usage, *tenant, held);
            }
        }
        totals
    }
}

fn scalars_of(facts: &FactConsumer) -> Scalars {
    let Some(inventory) = facts.inventory() else {
        return Scalars::default();
    };
    let state = facts.state();
    let draining = state.host().is_some_and(|host| host.draining);
    let headroom = if draining {
        ResourceVector::new()
    } else {
        free_of(inventory, state)
    };
    Scalars {
        capacity: strip(inventory.allocatable.clone()),
        headroom: strip(headroom),
    }
}

/// A node's free room: allocatable less committed and offered.
/// The most providers a replica's discovery index holds.
pub const MAX_RANGE_PROVIDERS: usize = 2_048;

/// A node's provider inventory as its facts last stated it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeInventory {
    /// The node.
    pub key: NodeKey,
    /// The manifests it holds any object of complete.
    pub manifests: std::collections::BTreeSet<[u8; 32]>,
    /// The publication roots it holds.
    pub roots: std::collections::BTreeSet<[u8; 32]>,
    /// The canonical blob documents it holds.
    pub documents: std::collections::BTreeSet<[u8; 32]>,
    /// The manifest each root it holds binds its artifact to, by artifact.
    pub bindings: std::collections::BTreeMap<String, [u8; 32]>,
    /// The peer reads it admitted when sampled.
    pub read_permits: u32,
    /// The buffer bytes those reads might take.
    pub buffer_bytes: u64,
    /// It drains: it is hinted to no reader.
    pub draining: bool,
    /// Its remote process's incarnation.
    pub generation: u64,
    /// The statement's number in that incarnation.
    pub sequence: u64,
    /// When the statement stops being valid, in Unix milliseconds.
    pub valid_until_ms: i64,
}

/// The 32 bytes of a 64-digit hex digest.
fn hex32(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

fn free_of(inventory: &Inventory, state: &NodeState) -> ResourceVector {
    match state.totals() {
        Some(totals) => inventory
            .allocatable
            .saturating_sub(&totals.committed)
            .saturating_sub(&totals.offered),
        None => inventory.allocatable.clone(),
    }
}

fn build_snapshot(entry: &NodeEntry) -> Option<NodeSnapshot> {
    let inventory = entry.facts.inventory()?;
    let state = entry.facts.state();
    let host = state.host().copied().unwrap_or_default();
    let mounts_held = state.mounts().unwrap_or(&[]);
    let mut mounts: Vec<MountRoom> = inventory
        .mount_providers
        .iter()
        .enumerate()
        .map(|(index, provider)| MountRoom {
            provider: provider.name.clone(),
            max_mounts: provider.max_mounts,
            held: mounts_held.get(index).copied().unwrap_or(0),
            withdrawn: provider.withdrawn,
        })
        .collect();
    mounts.sort_by(|left, right| left.provider.cmp(&right.provider));
    let mut warm_stock: BTreeMap<WarmKeyText, u64> = BTreeMap::new();
    for ((_, key), stock) in state.warm() {
        let sum = warm_stock.entry(key.clone()).or_insert(0);
        *sum = sum.saturating_add(stock.ready.saturating_add(stock.creating));
    }
    Some(NodeSnapshot {
        key: inventory.key.clone(),
        domain: inventory.domain.clone(),
        kind: inventory.kind,
        placeable: entry.live && !host.draining,
        capabilities: inventory.capabilities.clone(),
        cpu_templates: inventory.cpu_templates.clone(),
        restore_formats: inventory.restore_formats.clone(),
        origins: inventory.origins.clone(),
        memory_backends: inventory.memory_backends.clone(),
        withdrawn_memory_backends: inventory.withdrawn_memory_backends.clone(),
        root_realizations: inventory.root_realizations.clone(),
        withdrawn_root_realizations: inventory.withdrawn_root_realizations.clone(),
        agent_wire_majors: inventory.agent_wire_majors.clone(),
        mounts,
        catalog: inventory.catalog.meanings().to_vec(),
        allocatable: inventory.allocatable.clone(),
        free: free_of(inventory, state),
        pressure: host.pressure,
        traffic_degraded: host.traffic_degraded,
        holdings: state.holdings().map(|holdings| {
            holdings
                .templates
                .iter()
                .map(|(template, holding)| (template.clone(), holding.flags))
                .collect()
        }),
        holdings_revision: state.holdings().map_or(0, |holdings| holdings.revision),
        images: state.images().cloned().unwrap_or_default(),
        capacity_revision: state.totals().map_or(0, |totals| totals.capacity_revision),
        host_memory: host.host_memory,
        warm_stock,
    })
}

#[cfg(test)]
#[path = "view.test.rs"]
mod tests;
