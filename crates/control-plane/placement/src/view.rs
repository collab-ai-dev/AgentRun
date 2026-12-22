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
//!
//! When a node was last heard outlives its channel ([`NodeView::last_heard`]): a channel that ends
//! says nothing about the node, only silence does. The time of a frame is stamped through the
//! node's [`Pulse`], which needs no access to the view.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_identity::TenantId;
use agentrun_scheduling::{
    DomainId, NodeKey, NodeSnapshot, RefusalMemory, ResourceVector, SANDBOX, UnixMs, WarmKeyText,
};

use snafu::ResultExt;

use crate::error::{FactsSnafu, Result};
use agentrun_fact_wire::{
    Changes, DrainProgress, FactConsumer, FactEvent, FactPayload, Inventory, NodeState,
};

/// The nodes a round places on, in the order of their keys: shared handles, so a dispatch keeps
/// the list it was granted under while the view goes on.
pub type NodeList = Arc<[Arc<NodeSnapshot>]>;

/// What admission reads of the view: taken once a round, and complete without it.
#[derive(Clone, Debug)]
pub struct Cell {
    /// The node list.
    pub nodes: NodeList,
    /// How many nodes the membership names.
    pub membership: usize,
    /// The allocatable of live nodes.
    pub capacity: ResourceVector,
    /// The free room of live nodes that are not draining.
    pub headroom: ResourceVector,
    /// What each tenant holds whose holdings moved since the last cell was taken.
    pub moved: Vec<(TenantId, ResourceVector)>,
    /// The most of each resource one live node holds.
    pub bound: Option<ResourceVector>,
}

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

/// How many sandboxes a tenant runs that holds `usage`.
pub fn running_of(usage: &ResourceVector) -> u32 {
    u32::try_from(usage.get(SANDBOX)).unwrap_or(u32::MAX)
}

/// The beat of a node that has not stated its own.
pub const DEFAULT_BEAT_MS: u64 = 5_000;

/// How often a round looks at every node's liveness.
const REFRESH_EVERY_MS: u64 = 100;

/// When a node was last heard, shared by the view and the reader of the node's channel: the
/// reader stamps each frame as it comes, so a node never looks silent because the view was busy.
#[derive(Clone, Debug)]
pub struct Pulse(Arc<AtomicU64>);

impl Pulse {
    fn new(at: UnixMs) -> Self {
        Pulse(Arc::new(AtomicU64::new(at.0)))
    }

    /// The node was heard at `now`.
    pub fn beat(&self, now: UnixMs) {
        self.0.fetch_max(now.0, Ordering::AcqRel);
    }

    /// When the node was last heard.
    pub fn at(&self) -> UnixMs {
        UnixMs(self.0.load(Ordering::Acquire))
    }
}

/// When a node was last heard, and the beat it promised.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard {
    /// Its last frame of any kind.
    pub at: UnixMs,
    /// Its beat.
    pub beat_ms: u64,
}

/// What the view keeps of a member whose channel ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Departed {
    heard: Heard,
    counted_to: u64,
    fell_at: Option<UnixMs>,
}

fn add(sum: &mut ResourceVector, more: &ResourceVector) {
    // A node whose totals overflow the sum adds nothing.
    let _ = sum.checked_add_assign(more);
}

fn sub(sum: &mut ResourceVector, less: &ResourceVector) {
    sum.saturating_sub_assign(less);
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
    pulse: Pulse,
    /// The beat it stated on its last channel, until this one states it.
    last_beat_ms: Option<u64>,
    /// The highest capacity revision it reported, on this channel or an earlier one.
    counted_to: u64,
    /// When it last reported a lower one: its count began again, and no revision it named before
    /// is ever reached.
    fell_at: Option<UnixMs>,
    live: bool,
    gap_since: Option<UnixMs>,
    refusals: Arc<RefusalMemory>,
    snapshot: Option<Arc<NodeSnapshot>>,
    /// Its provider inventory as last stated.
    range: Option<Arc<RangeInventory>>,
}

impl NodeEntry {
    fn beat_ms(&self) -> Option<u64> {
        self.facts
            .inventory()
            .map(|inventory| inventory.beat_ms)
            .or(self.last_beat_ms)
    }

    fn compute_live(
        &self,
        member: bool,
        domain: &DomainId,
        silent_beats: u64,
        now: UnixMs,
    ) -> bool {
        member
            && self.facts.is_open()
            && self.facts.inventory().is_some_and(|inventory| {
                inventory.domain == *domain
                    && now.since(self.pulse.at()) < silent_beats.saturating_mul(inventory.beat_ms)
            })
    }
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
    /// Raised by every change of the membership.
    membership_epoch: u64,
    nodes: BTreeMap<NodeKey, NodeEntry>,
    /// When each member whose channel ended was last heard.
    departed: BTreeMap<NodeKey, Departed>,
    /// The nodes whose capacity revision rose since the engine last asked.
    reported: BTreeSet<NodeKey>,
    /// The nodes whose capacity revision fell, until the next round takes them.
    fell: BTreeSet<NodeKey>,
    totals: LiveTotals,
    /// The tenants whose holdings moved since a cell was last taken.
    moved: BTreeSet<TenantId>,
    /// How many nodes are live.
    live: usize,
    /// The node list as last built; none once a node of it changed.
    list: Option<NodeList>,
    /// The provider inventories as last collected; none once one of them changed.
    ranges: Option<Arc<[Arc<RangeInventory>]>>,
    /// The most of each resource one live node holds; none until it is worked out again.
    bound: Option<ResourceVector>,
    refreshed: Option<UnixMs>,
}

impl NodeView {
    /// An empty view of `domain`'s nodes; a node is silent after `silent_beats` beats.
    pub fn new(domain: DomainId, silent_beats: u32) -> Self {
        NodeView {
            domain,
            silent_beats: u64::from(silent_beats.max(1)),
            membership: BTreeSet::new(),
            membership_epoch: 0,
            nodes: BTreeMap::new(),
            departed: BTreeMap::new(),
            reported: BTreeSet::new(),
            fell: BTreeSet::new(),
            totals: LiveTotals::default(),
            moved: BTreeSet::new(),
            live: 0,
            list: None,
            ranges: None,
            bound: None,
            refreshed: None,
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

    /// The number of times the membership changed.
    pub fn membership_epoch(&self) -> u64 {
        self.membership_epoch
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
        if self.membership != membership {
            self.membership = membership;
            self.membership_epoch += 1;
        }
        for key in &gone {
            self.detach(key);
        }
        let membership = &self.membership;
        self.departed.retain(|key, _| membership.contains(key));
        gone
    }

    /// Starts a node's facts over for a new channel: its last state stays out until the
    /// channel's opening frames arrive. Answers the pulse the channel's reader stamps.
    pub fn attach(&mut self, key: NodeKey, now: UnixMs) -> Pulse {
        self.detach(&key);
        let pulse = Pulse::new(now);
        let departed = self.departed.remove(&key);
        self.nodes.insert(
            key.clone(),
            NodeEntry {
                last_beat_ms: departed.map(|before| before.heard.beat_ms),
                counted_to: departed.map_or(0, |before| before.counted_to),
                fell_at: departed.and_then(|before| before.fell_at),
                facts: FactConsumer::new(key, false),
                pulse: pulse.clone(),
                live: false,
                gap_since: None,
                refusals: Arc::default(),
                snapshot: None,
                range: None,
            },
        );
        pulse
    }

    /// Drops every fact of a node: a lost channel drops the node's state at once. When a member
    /// was last heard stays, for as long as it is a member.
    pub fn detach(&mut self, key: &NodeKey) -> bool {
        let Some(entry) = self.nodes.get(key) else {
            return false;
        };
        if entry.live {
            self.withdraw(key);
        }
        let Some(entry) = self.nodes.remove(key) else {
            return false;
        };
        self.list = None;
        self.ranges = None;
        if self.membership.contains(key) {
            self.departed.insert(
                key.clone(),
                Departed {
                    heard: Heard {
                        at: entry.pulse.at(),
                        beat_ms: entry.beat_ms().unwrap_or(DEFAULT_BEAT_MS),
                    },
                    counted_to: entry.counted_to,
                    fell_at: entry.fell_at,
                },
            );
        }
        true
    }

    /// Whether the view holds a channel to the node.
    pub fn is_attached(&self, key: &NodeKey) -> bool {
        self.nodes.contains_key(key)
    }

    /// When the node was last heard, also after its channel ended; none for a node that is no
    /// member or was never dialled, of which silence says nothing.
    pub fn last_heard(&self, key: &NodeKey) -> Option<Heard> {
        match self.nodes.get(key) {
            Some(entry) => Some(Heard {
                at: entry.pulse.at(),
                beat_ms: entry.beat_ms().unwrap_or(DEFAULT_BEAT_MS),
            }),
            None => self.departed.get(key).map(|departed| departed.heard),
        }
    }

    /// Whether the node said nothing for its silent beats.
    pub fn is_silent(&self, key: &NodeKey, now: UnixMs) -> bool {
        self.last_heard(key).is_some_and(|heard| {
            now.since(heard.at) >= self.silent_beats.saturating_mul(heard.beat_ms)
        })
    }

    /// Records a frame of any kind from the node at `now`: it keeps the node live.
    pub fn heard(&mut self, key: &NodeKey, now: UnixMs) {
        if let Some(entry) = self.nodes.get_mut(key) {
            entry.pulse.beat(now);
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
        entry.pulse.beat(now);
        let was_live = entry.live;
        let before = was_live.then(|| self.scalars(key)).flatten();
        let before_tenants: Option<BTreeMap<TenantId, ResourceVector>> = match payload {
            FactPayload::Inventory(_) if was_live => Some(self.tenant_map(key)),
            _ => None,
        };
        let Some(entry) = self.nodes.get_mut(key) else {
            return Ok(Applied::NotAttached);
        };
        let revision = |facts: &FactConsumer| {
            facts
                .state()
                .totals()
                .map_or(0, |totals| totals.capacity_revision)
        };
        let revision_before = revision(&entry.facts);
        let event = entry.facts.apply(payload).context(FactsSnafu)?;
        entry.snapshot = None;
        self.list = None;
        let reported = revision(&entry.facts);
        if reported != revision_before {
            self.reported.insert(key.clone());
            if reported > 0 && reported < entry.counted_to {
                entry.fell_at = Some(now);
                self.fell.insert(key.clone());
            }
            entry.counted_to = reported;
        }
        match &event {
            FactEvent::Inventory { .. } => {
                self.bound = None;
                // Every inventory the view applies clears the node's refusal memory.
                entry.refusals = Arc::default();
                entry.gap_since = None;
            }
            FactEvent::State(changes) => {
                entry.gap_since = None;
                if changes.full
                    || matches!(payload, FactPayload::State(report) if report.range_provider.is_some())
                {
                    entry.range = range_of(key, entry.facts.state()).map(Arc::new);
                    self.ranges = None;
                }
            }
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
                            self.sub_usage(*tenant, held);
                        }
                        for (tenant, held) in self.tenant_map(key) {
                            self.add_usage(tenant, &held);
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
                    self.sub_usage(*tenant, held);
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
            if entry.live != live {
                self.live = if live {
                    self.live.saturating_add(1)
                } else {
                    self.live.saturating_sub(1)
                };
            }
            entry.live = live;
            entry.snapshot = None;
            self.list = None;
            self.bound = None;
        }
    }

    fn add_usage(&mut self, tenant: TenantId, held: &ResourceVector) {
        self.moved.insert(tenant);
        add_usage(&mut self.totals.usage, tenant, held);
    }

    fn sub_usage(&mut self, tenant: TenantId, held: &ResourceVector) {
        self.moved.insert(tenant);
        sub_usage(&mut self.totals.usage, tenant, held);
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
            self.sub_usage(*tenant, held);
        }
        for (tenant, held) in &after {
            self.add_usage(*tenant, held);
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
            self.add_usage(tenant, &held);
        }
    }

    fn withdraw(&mut self, key: &NodeKey) {
        let Some(scalars) = self.scalars(key) else {
            return;
        };
        sub(&mut self.totals.capacity, &scalars.capacity);
        sub(&mut self.totals.headroom, &scalars.headroom);
        for (tenant, held) in self.tenant_map(key) {
            self.sub_usage(tenant, &held);
        }
        self.set_live(key, false);
    }

    fn compute_live(&self, key: &NodeKey, now: UnixMs) -> bool {
        self.nodes.get(key).is_some_and(|entry| {
            entry.compute_live(
                self.membership.contains(key),
                &self.domain,
                self.silent_beats,
                now,
            )
        })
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

    /// Moves every node's liveness to `now`: a node silent past its beats leaves the totals, and
    /// one heard again joins them.
    pub fn refresh(&mut self, now: UnixMs) {
        self.refreshed = Some(now);
        let moved: Vec<NodeKey> = self
            .nodes
            .iter()
            .filter(|(key, entry)| {
                // An attached node is a member: one that leaves the membership is detached.
                entry.live
                    != entry.compute_live(
                        self.membership.contains(*key),
                        &self.domain,
                        self.silent_beats,
                        now,
                    )
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in moved {
            self.refresh_node(&key, now);
        }
    }

    /// [`NodeView::refresh`] and the end of expired refusals, at most every
    /// [`REFRESH_EVERY_MS`]: arrivals start rounds faster than any node goes silent.
    pub fn keep(&mut self, now: UnixMs) {
        if self
            .refreshed
            .is_some_and(|last| now >= last && now.since(last) < REFRESH_EVERY_MS)
        {
            return;
        }
        self.refresh(now);
        self.prune_refusals(now);
    }

    /// Takes the nodes whose capacity revision fell since the last call: what waits for one they
    /// named before waits for nothing.
    pub fn take_fallen(&mut self) -> BTreeSet<NodeKey> {
        std::mem::take(&mut self.fell)
    }

    /// Whether `key`'s count began again after `sent`: a revision it names to a call sent then
    /// may be of the count before.
    pub fn fell_since(&self, key: &NodeKey, sent: UnixMs) -> bool {
        self.nodes
            .get(key)
            .and_then(|entry| entry.fell_at)
            .is_some_and(|fell| fell >= sent)
    }

    /// Takes the nodes whose capacity revision rose since the last call.
    pub fn take_reported(&mut self) -> BTreeSet<NodeKey> {
        std::mem::take(&mut self.reported)
    }

    /// The capacity revision of the node's last report; 0 before it.
    pub fn capacity_revision(&self, key: &NodeKey) -> u64 {
        self.state(key)
            .and_then(NodeState::totals)
            .map_or(0, |totals| totals.capacity_revision)
    }

    /// The most of each resource one live node holds, a draining one included: its drain ends,
    /// so a create only it can hold waits for it. None while no node is live.
    pub fn bound(&mut self) -> Option<&ResourceVector> {
        if self.bound.is_none() {
            let mut bound = ResourceVector::new();
            let mut live = false;
            for entry in self.nodes.values().filter(|entry| entry.live) {
                if let Some(inventory) = entry.facts.inventory() {
                    live = true;
                    bound.raise_to(&inventory.allocatable);
                }
            }
            self.bound = live.then_some(bound);
        }
        self.bound.as_ref()
    }

    /// How many nodes are live.
    pub fn live_nodes(&self) -> usize {
        self.live
    }

    /// Whether a node is live.
    pub fn is_live(&self, key: &NodeKey) -> bool {
        self.nodes.get(key).is_some_and(|entry| entry.live)
    }

    /// Whether a node is live at `now`, whether or not a round has looked at it since.
    pub fn is_live_at(&self, key: &NodeKey, now: UnixMs) -> bool {
        self.compute_live(key, now)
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

    /// Changes what is remembered of a node's refusals: the next node list carries it, and a
    /// list handed out before keeps what it had.
    pub fn remember(&mut self, key: &NodeKey, change: impl FnOnce(&mut RefusalMemory)) {
        if let Some(entry) = self.nodes.get_mut(key) {
            change(Arc::make_mut(&mut entry.refusals));
            entry.snapshot = None;
            self.list = None;
        }
    }

    /// The provider inventory each opened node's facts last stated: the replica's index of who
    /// holds what for peer discovery, of at most [`MAX_RANGE_PROVIDERS`] providers.
    pub fn range_inventories(&mut self) -> Arc<[Arc<RangeInventory>]> {
        let nodes = &self.nodes;
        Arc::clone(self.ranges.get_or_insert_with(|| {
            nodes
                .values()
                .filter(|entry| entry.facts.is_open())
                .filter_map(|entry| entry.range.clone())
                .take(MAX_RANGE_PROVIDERS)
                .collect()
        }))
    }

    /// Prunes every node's expired refusals; one that expired is never read, so no list is
    /// built again for it.
    pub fn prune_refusals(&mut self, now: UnixMs) {
        for entry in self.nodes.values_mut() {
            if entry.refusals.has_expired(now) {
                Arc::make_mut(&mut entry.refusals).prune(now);
            }
        }
    }

    /// What admission reads; none while no node takes creates.
    pub fn cell(&mut self) -> Option<Cell> {
        let nodes = self.nodes();
        if !nodes.iter().any(|node| node.placeable) {
            return None;
        }
        let bound = self.bound().cloned();
        let moved = std::mem::take(&mut self.moved)
            .into_iter()
            .map(|tenant| {
                let held = self.totals.usage.get(&tenant).cloned().unwrap_or_default();
                (tenant, held)
            })
            .collect();
        Some(Cell {
            nodes,
            membership: self.membership.len(),
            capacity: self.totals.capacity.clone(),
            headroom: self.totals.headroom.clone(),
            moved,
            bound,
        })
    }

    /// The node list of a round: every node whose stream has opened, as shared handles; only
    /// the nodes that changed are rebuilt.
    pub fn nodes(&mut self) -> NodeList {
        if let Some(list) = &self.list {
            return Arc::clone(list);
        }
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
        let list: NodeList = list.into();
        self.list = Some(Arc::clone(&list));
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
        capacity: inventory.allocatable.clone(),
        headroom,
    }
}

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

fn range_of(key: &NodeKey, state: &NodeState) -> Option<RangeInventory> {
    let inventory = state.range_provider()?.inventory.as_ref()?;
    let digests = |list: &[Vec<u8>]| -> BTreeSet<[u8; 32]> {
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
            .filter_map(|(artifact, manifest)| Some((artifact.clone(), hex32(manifest)?)))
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

/// A node's free room: allocatable less committed and offered.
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
    let mut warm_stock: BTreeMap<WarmKeyText, u64> = BTreeMap::new();
    for ((_, key), stock) in state.warm() {
        let sum = warm_stock.entry(key.clone()).or_insert(0);
        *sum = sum.saturating_add(stock.ready.saturating_add(stock.creating));
    }
    let mut snapshot = inventory.snapshot();
    // The report counts the mounts in the inventory's order.
    for (provider, held) in inventory
        .mount_providers
        .iter()
        .zip(state.mounts().unwrap_or(&[]))
    {
        if let Some(room) = snapshot
            .mounts
            .iter_mut()
            .find(|room| room.provider == provider.name)
        {
            room.held = *held;
        }
    }
    Some(NodeSnapshot {
        live: entry.live,
        placeable: entry.live && !host.draining,
        operator_drain: state
            .host()
            .is_some_and(|host| host.drain_progress != DrainProgress::Open),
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
        refusals: Arc::clone(&entry.refusals),
        ..snapshot
    })
}

#[cfg(test)]
#[path = "view.test.rs"]
mod tests;
