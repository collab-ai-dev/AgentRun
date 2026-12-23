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
//! The [`NodeList`] a round places on is kept too: a node that changed is put in its place anew,
//! and only one that comes or goes has the list made again.
//!
//! When a node was last heard outlives its channel ([`NodeView::last_heard`]): a channel that ends
//! says nothing about the node, only silence does. The time of a frame is stamped through the
//! node's [`Pulse`], which needs no access to the view.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_identity::TenantId;
use agentrun_scheduling::{
    DomainId, Holding, NodeKey, NodeSnapshot, RefusalMemory, ResourceVector, SANDBOX, SharedMap,
    UnixMs,
};

use crate::nodes::HolderIndex;
pub use crate::nodes::NodeList;
use crate::slot::Update;
use crate::takes::StockView;
use agentrun_fact_wire::{DrainProgress, Facts, Held, Inventory, NodeState};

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

/// How long after a node's last frame its beat of `beat_ms` is overdue: half a beat late.
const fn quiet_after(beat_ms: u64) -> u64 {
    beat_ms.saturating_add(beat_ms / 2)
}

/// When a node was last heard, shared by the view and the reader of the node's channel: the
/// reader stamps each frame as it comes, so a node never looks silent because the view was busy.
#[derive(Clone, Debug)]
pub struct Pulse(Arc<AtomicU64>);

impl Pulse {
    /// Of a channel that opened at `at`.
    pub fn new(at: UnixMs) -> Self {
        Pulse(Arc::new(AtomicU64::new(at.0)))
    }

    /// The node was heard at `now`.
    pub fn beat(&self, now: UnixMs) {
        self.0.fetch_max(now.0, Ordering::AcqRel);
    }

    /// Whether both are of one channel.
    pub fn is(&self, other: &Pulse) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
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

fn add_usage(usage: &mut BTreeMap<TenantId, ResourceVector>, tenant: TenantId, held: Held<'_>) {
    if held.is_zero() {
        return;
    }
    // A node whose quantities overflow the sum adds nothing.
    let _ = usage
        .entry(tenant)
        .or_default()
        .checked_add_each(held.iter());
}

fn sub_usage(usage: &mut BTreeMap<TenantId, ResourceVector>, tenant: TenantId, held: Held<'_>) {
    if let Some(sum) = usage.get_mut(&tenant) {
        sum.saturating_sub_each(held.iter());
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
    facts: Facts,
    pulse: Pulse,
    /// The beat it stated on its last channel, until this one states it.
    last_beat_ms: Option<u64>,
    /// The highest capacity revision it reported, on this channel or an earlier one.
    counted_to: u64,
    /// When it last reported a lower one: its count began again, and no revision it named before
    /// is ever reached.
    fell_at: Option<UnixMs>,
    live: bool,
    /// It is live and its beat is overdue.
    quiet: bool,
    /// When it is looked at next if nothing more is heard of it, as filed: when its beat is
    /// overdue, then when it goes silent; none while it is not live.
    due: Option<UnixMs>,
    refusals: Arc<RefusalMemory>,
    /// Its number in the index of template holders.
    ordinal: u32,
    /// Where it stands in the kept list; none while it is not in it.
    place: Option<usize>,
    /// Its provider inventory as last stated.
    range: Option<Arc<RangeInventory>>,
}

impl NodeEntry {
    fn beat_ms(&self) -> Option<u64> {
        self.facts
            .inventory
            .as_ref()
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
            && self.facts.inventory.as_ref().is_some_and(|inventory| {
                inventory.traits.domain == *domain
                    && now.since(self.pulse.at()) < silent_beats.saturating_mul(inventory.beat_ms)
            })
    }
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
    /// The node list as last handed out.
    list: NodeList,
    /// The places of the kept list whose node changed since.
    dirty: BTreeSet<usize>,
    /// A node came into the list or left it: it is made again.
    relist: bool,
    holders: HolderIndex,
    /// The provider inventories as last collected; none once one of them changed.
    ranges: Option<Arc<[Arc<RangeInventory>]>>,
    /// The most of each resource one live node holds; none until it is worked out again.
    bound: Option<ResourceVector>,
    refreshed: Option<UnixMs>,
    /// The live nodes by the instant their beat is overdue, or they go silent, at the earliest.
    due: BTreeSet<(UnixMs, NodeKey)>,
    /// The live nodes whose beat is overdue.
    quiet: BTreeSet<NodeKey>,
    /// The attached nodes that are not live.
    waiting: BTreeSet<NodeKey>,
    /// The nodes whose refusals are remembered.
    refusing: BTreeSet<NodeKey>,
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
            list: NodeList::default(),
            dirty: BTreeSet::new(),
            relist: false,
            holders: HolderIndex::default(),
            ranges: None,
            bound: None,
            refreshed: None,
            due: BTreeSet::new(),
            quiet: BTreeSet::new(),
            waiting: BTreeSet::new(),
            refusing: BTreeSet::new(),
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
        let ordinal = self.holders.join();
        self.waiting.insert(key.clone());
        self.nodes.insert(
            key,
            NodeEntry {
                last_beat_ms: departed.map(|before| before.heard.beat_ms),
                counted_to: departed.map_or(0, |before| before.counted_to),
                fell_at: departed.and_then(|before| before.fell_at),
                facts: Facts::default(),
                pulse: pulse.clone(),
                live: false,
                quiet: false,
                due: None,
                refusals: Arc::default(),
                ordinal,
                place: None,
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
            let facts = entry.facts.clone();
            self.withdraw(key, &facts);
        }
        let Some(entry) = self.nodes.remove(key) else {
            return false;
        };
        self.waiting.remove(key);
        self.refusing.remove(key);
        self.relist |= entry.place.is_some();
        self.holders.leave(entry.ordinal, templates(&entry.facts));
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

    /// Takes what the reader of the channel `pulse` is of made of its node's facts. Answers
    /// whether it was taken: a node outside the membership and a channel that is not the node's
    /// current one change nothing.
    pub fn put(&mut self, key: &NodeKey, pulse: &Pulse, update: Update, now: UnixMs) -> bool {
        if !self.membership.contains(key) {
            return false;
        }
        let Some(entry) = self
            .nodes
            .get_mut(key)
            .filter(|entry| entry.pulse.is(pulse))
        else {
            return false;
        };
        let before = std::mem::replace(&mut entry.facts, update.facts);
        self.holders
            .moved(entry.ordinal, templates(&before), templates(&entry.facts));
        self.dirty.extend(entry.place);
        self.relist |= entry.place.is_some() != entry.facts.is_open();
        if update.inventory {
            self.bound = None;
            entry.refusals = Arc::default();
            self.refusing.remove(key);
        }
        let same_range = match (
            before.state.range_provider(),
            entry.facts.state.range_provider(),
        ) {
            (Some(before), Some(after)) => std::ptr::eq(before, after),
            (None, None) => true,
            _ => false,
        };
        if !same_range {
            entry.range = range_of(key, &entry.facts.state).map(Arc::new);
            self.ranges = None;
        }
        let revision = |facts: &Facts| {
            facts
                .state
                .totals()
                .map_or(0, |totals| totals.capacity_revision)
        };
        let reported = revision(&entry.facts);
        if reported != revision(&before) || update.fell {
            self.reported.insert(key.clone());
            if update.fell || (reported > 0 && reported < entry.counted_to) {
                entry.fell_at = Some(now);
                self.fell.insert(key.clone());
            }
            entry.counted_to = reported;
        }
        let after = entry.facts.clone();
        match (entry.live, self.compute_live(key, now)) {
            (true, true) => {
                let (was, is) = (scalars_of(&before), scalars_of(&after));
                if was != is {
                    sub(&mut self.totals.capacity, &was.capacity);
                    add(&mut self.totals.capacity, &is.capacity);
                    sub(&mut self.totals.headroom, &was.headroom);
                    add(&mut self.totals.headroom, &is.headroom);
                }
                for (tenant, was, is) in NodeState::moved_tenants(&before.state, &after.state) {
                    if let Some(was) = was {
                        self.sub_usage(*tenant, was);
                    }
                    if let Some(is) = is {
                        self.add_usage(*tenant, is);
                    }
                }
            }
            (true, false) => {
                // The node leaves the totals by this fact: with what it held before.
                self.withdraw(key, &before);
            }
            (false, true) => {
                self.set_live(key, true);
                self.contribute(&after);
            }
            (false, false) => {}
        }
        if update.inventory {
            // It may state another beat.
            self.file_due(key);
        }
        true
    }

    /// Detaches a node whose channel `pulse` is of ended. Answers whether it did: the end of an
    /// earlier channel changes nothing.
    pub fn ended(&mut self, key: &NodeKey, pulse: &Pulse) -> bool {
        let current = self
            .nodes
            .get(key)
            .is_some_and(|entry| entry.pulse.is(pulse));
        current && self.detach(key)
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
            self.dirty.extend(entry.place);
            self.bound = None;
            if live {
                self.waiting.remove(key);
            } else {
                entry.quiet = false;
                self.quiet.remove(key);
                self.waiting.insert(key.clone());
            }
        }
        self.file_due(key);
    }

    /// Files when the node is looked at next: when its beat is overdue if nothing more is heard of
    /// it, and once it is, when it goes silent.
    fn file_due(&mut self, key: &NodeKey) {
        let Some(entry) = self.nodes.get_mut(key) else {
            return;
        };
        let due = entry.live.then(|| {
            let beat_ms = entry.beat_ms().unwrap_or(DEFAULT_BEAT_MS);
            let silent = self.silent_beats.saturating_mul(beat_ms);
            let quiet = quiet_after(beat_ms).min(silent);
            entry
                .pulse
                .at()
                .plus(if entry.quiet { silent } else { quiet })
        });
        if due != entry.due {
            if let Some(was) = std::mem::replace(&mut entry.due, due) {
                self.due.remove(&(was, key.clone()));
            }
            self.due.extend(due.map(|due| (due, key.clone())));
        }
    }

    fn add_usage(&mut self, tenant: TenantId, held: Held<'_>) {
        self.moved.insert(tenant);
        add_usage(&mut self.totals.usage, tenant, held);
    }

    fn sub_usage(&mut self, tenant: TenantId, held: Held<'_>) {
        self.moved.insert(tenant);
        sub_usage(&mut self.totals.usage, tenant, held);
    }

    fn contribute(&mut self, facts: &Facts) {
        let scalars = scalars_of(facts);
        add(&mut self.totals.capacity, &scalars.capacity);
        add(&mut self.totals.headroom, &scalars.headroom);
        for (tenant, held) in facts.state.tenants() {
            self.add_usage(*tenant, held);
        }
    }

    fn withdraw(&mut self, key: &NodeKey, facts: &Facts) {
        let scalars = scalars_of(facts);
        sub(&mut self.totals.capacity, &scalars.capacity);
        sub(&mut self.totals.headroom, &scalars.headroom);
        for (tenant, held) in facts.state.tenants() {
            self.sub_usage(*tenant, held);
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
        let (was_live, facts) = (entry.live, entry.facts.clone());
        match (was_live, self.compute_live(key, now)) {
            (true, false) => self.withdraw(key, &facts),
            (false, true) => {
                self.set_live(key, true);
                self.contribute(&facts);
            }
            _ => {}
        }
        let Some(entry) = self.nodes.get_mut(key) else {
            return;
        };
        let beat_ms = entry.beat_ms().unwrap_or(DEFAULT_BEAT_MS);
        let quiet = entry.live && now.since(entry.pulse.at()) >= quiet_after(beat_ms);
        if quiet != entry.quiet {
            entry.quiet = quiet;
            self.dirty.extend(entry.place);
            if quiet {
                self.quiet.insert(key.clone());
            } else {
                self.quiet.remove(key);
            }
        }
    }

    /// Moves every node's liveness to `now`: a node silent past its beats leaves the totals, and
    /// one heard again joins them; one whose beat is overdue is quiet until it is heard. A node
    /// that speaks is looked at once in a beat and a half and not before: what is heard of it
    /// meanwhile only puts the instant off.
    pub fn refresh(&mut self, now: UnixMs) {
        self.refreshed = Some(now);
        let mut looked: Vec<NodeKey> = self.waiting.iter().chain(&self.quiet).cloned().collect();
        while self.due.first().is_some_and(|(due, _)| *due <= now) {
            let Some((_, key)) = self.due.pop_first() else {
                break;
            };
            if let Some(entry) = self.nodes.get_mut(&key) {
                entry.due = None;
            }
            looked.push(key);
        }
        for key in looked {
            self.refresh_node(&key, now);
            self.file_due(&key);
        }
    }

    /// [`NodeView::refresh`] and the end of expired refusals, at most every
    /// [`REFRESH_EVERY_MS`]: arrivals start rounds faster than any node goes silent. Answers
    /// whether it was time.
    pub fn keep(&mut self, now: UnixMs) -> bool {
        if self
            .refreshed
            .is_some_and(|last| now >= last && now.since(last) < REFRESH_EVERY_MS)
        {
            return false;
        }
        self.refresh(now);
        self.prune_refusals(now);
        true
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
                if let Some(inventory) = entry.facts.inventory.as_ref() {
                    live = true;
                    bound.raise_to(&inventory.allocatable);
                }
            }
            self.bound = live.then_some(bound);
        }
        self.bound.as_ref()
    }

    /// Whether so many of the membership's nodes are live, nine in ten, that what none of them
    /// can hold no node of the cell can.
    pub fn is_surveyed(&self) -> bool {
        self.live_nodes() * 10 >= self.membership.len() * 9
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

    /// What the node of an open channel holds of idle stock, and what a take ranks it by.
    pub fn stock_view(&self, key: &NodeKey) -> Option<StockView> {
        let entry = self.nodes.get(key).filter(|entry| entry.facts.is_open())?;
        let inventory = entry.facts.inventory.as_ref()?;
        let state = &entry.facts.state;
        let host = state.host().copied().unwrap_or_default();
        Some(StockView {
            pulse: entry.pulse.clone(),
            quiet_after_ms: quiet_after(inventory.beat_ms),
            silent_after_ms: self.silent_beats.saturating_mul(inventory.beat_ms),
            stock: if inventory.traits.domain == self.domain {
                state.warm().clone()
            } else {
                SharedMap::new()
            },
            draining: host.draining,
            pressure: host.pressure,
            traffic_degraded: host.traffic_degraded,
        })
    }

    /// A node's beat, from its inventory.
    pub fn beat_ms(&self, key: &NodeKey) -> Option<u64> {
        self.inventory(key).map(|inventory| inventory.beat_ms)
    }

    /// A node's inventory.
    pub fn inventory(&self, key: &NodeKey) -> Option<&Arc<Inventory>> {
        self.nodes
            .get(key)
            .and_then(|entry| entry.facts.inventory.as_ref())
    }

    /// A node's applied state.
    pub fn state(&self, key: &NodeKey) -> Option<&NodeState> {
        self.nodes.get(key).map(|entry| &entry.facts.state)
    }

    /// Changes what is remembered of a node's refusals: the next node list carries it, and a
    /// list handed out before keeps what it had.
    pub fn remember(&mut self, key: &NodeKey, change: impl FnOnce(&mut RefusalMemory)) {
        if let Some(entry) = self.nodes.get_mut(key) {
            change(Arc::make_mut(&mut entry.refusals));
            self.dirty.extend(entry.place);
            self.refusing.insert(key.clone());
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

    /// Prunes the nodes' expired refusals; one that expired is never read, so no list is built
    /// again for it.
    pub fn prune_refusals(&mut self, now: UnixMs) {
        let nodes = &mut self.nodes;
        self.refusing.retain(|key| {
            let Some(entry) = nodes.get_mut(key) else {
                return false;
            };
            if entry.refusals.has_expired(now) {
                Arc::make_mut(&mut entry.refusals).prune(now);
            }
            !entry.refusals.is_empty()
        });
    }

    /// What admission reads; none while no node takes creates.
    pub fn cell(&mut self) -> Option<Cell> {
        let nodes = self.nodes();
        if !nodes.takes_creates() {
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

    /// The node list of a round: every node whose stream has opened. Only what changed since the
    /// last one is made again, and that one stays as it is for whoever holds it.
    pub fn nodes(&mut self) -> NodeList {
        let dirty = std::mem::take(&mut self.dirty);
        if std::mem::take(&mut self.relist) {
            let before = self.list.clone();
            let mut listed = Vec::with_capacity(self.nodes.len());
            for entry in self.nodes.values_mut() {
                let kept = entry
                    .place
                    .take()
                    .filter(|place| !dirty.contains(place))
                    .map(|place| Arc::clone(&before[place]));
                if let Some(node) = kept.or_else(|| snapshot_of(entry).map(Arc::new)) {
                    entry.place = Some(listed.len());
                    listed.push((entry.ordinal, node));
                }
            }
            self.list.list(listed);
        } else {
            for place in dirty {
                let snapshot = self.nodes.get(&self.list[place].key).and_then(snapshot_of);
                if let Some(snapshot) = snapshot {
                    self.list.replace(place, Arc::new(snapshot));
                }
            }
        }
        self.list.hold(&self.holders);
        self.list.clone()
    }

    /// Every node as the list must show it, made from its facts alone.
    pub fn nodes_rebuilt(&self) -> Vec<NodeSnapshot> {
        self.nodes.values().filter_map(snapshot_of).collect()
    }

    /// The totals computed from scratch over the live nodes.
    pub fn rebuild_totals(&self) -> LiveTotals {
        let mut totals = LiveTotals::default();
        for entry in self.nodes.values().filter(|entry| entry.live) {
            let scalars = scalars_of(&entry.facts);
            add(&mut totals.capacity, &scalars.capacity);
            add(&mut totals.headroom, &scalars.headroom);
            for (tenant, held) in entry.facts.state.tenants() {
                add_usage(&mut totals.usage, *tenant, held);
            }
        }
        totals
    }
}

/// The templates a node's facts say it holds; none until it publishes its holdings.
fn templates(facts: &Facts) -> Option<&SharedMap<Arc<str>, Holding>> {
    facts.state.holdings().map(|holdings| &holdings.templates)
}

fn scalars_of(facts: &Facts) -> Scalars {
    let Some(inventory) = &facts.inventory else {
        return Scalars::default();
    };
    let state = &facts.state;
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

/// The node as the list shows it; none until its stream has opened. It shares with the facts
/// everything but its room.
fn snapshot_of(entry: &NodeEntry) -> Option<NodeSnapshot> {
    if !entry.facts.is_open() {
        return None;
    }
    let inventory = entry.facts.inventory.as_ref()?;
    let state = &entry.facts.state;
    let host = state.host().copied().unwrap_or_default();
    Some(NodeSnapshot {
        key: inventory.key.clone(),
        tag: inventory.tag,
        traits: Arc::clone(&inventory.traits),
        live: entry.live,
        placeable: entry.live && !host.draining,
        quiet: entry.quiet,
        operator_drain: state
            .host()
            .is_some_and(|host| host.drain_progress != DrainProgress::Open),
        allocatable: inventory.allocatable.clone(),
        free: free_of(inventory, state),
        pressure: host.pressure,
        traffic_degraded: host.traffic_degraded,
        starting: state.counts().map_or(0, |counts| counts.inflight),
        free_disk_mib: state
            .disk()
            .map(|disk| disk.free_sandbox_bytes.min(disk.free_artifact_bytes) >> 20),
        mounts_held: inventory.mounts_held(state.mounts().unwrap_or(&[])),
        holdings: templates(&entry.facts).cloned(),
        holdings_revision: state.holdings().map_or(0, |holdings| holdings.revision),
        images: state.images().cloned().unwrap_or_default(),
        capacity_revision: state.totals().map_or(0, |totals| totals.capacity_revision),
        host_memory: host.host_memory,
        warm_stock: state.warm().clone(),
        refusals: Arc::clone(&entry.refusals),
    })
}

#[cfg(test)]
#[path = "view.test.rs"]
mod tests;
