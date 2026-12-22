//! State reports: the node's state at one instant ([`StateSnapshot`]), its publication under a
//! rising `state_seq` ([`StatePublisher`]), and each stream's encoder of full and change reports
//! against what it sent last ([`StateEncoder`]), with the stream's tenant ordinals
//! ([`TenantOrdinals`]).
//!
//! A snapshot reads the ledger and the live rows, the placement actor's queue and the ledger's
//! offers, the warm index, the template holdings, the checkpoints the node holds decoded and the
//! mount plane's live mounts. Disk and network are not measured and are never sent; the range
//! provider's inventory is the remote process's, so the section is stated absent (the node
//! hints nothing) in a full report.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use agentrun_fact_wire::digest::{holding_entry_hash, tenant_entry_hash, warm_entry_hash};
use agentrun_fact_wire::node::v1 as facts;
use agentrun_fact_wire::{TENANT_ORDINALS, WARM_KEY_ORDINALS};
use agentrun_identity::TenantId;
use agentrun_launch::{Charge, PressureLevel};
use agentrun_node::{CHECKPOINT_KIND, DrainProgress, Engine, FenceReason, SNAPSHOT_KIND};
use agentrun_node_store::NodeState;
use agentrun_scheduling::standard_catalog;
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;
use snafu::ResultExt;

use crate::error::{LaunchSnafu, NodeApiError, Result, StoreSnafu};
use crate::facts::holdings::{Holdings, TemplateHoldings};

/// The node's resource catalog: the standard descriptors, in their order.
#[derive(Clone, Debug)]
pub(crate) struct CatalogIndex {
    wire: facts::ResourceCatalog,
    names: Vec<String>,
}

impl CatalogIndex {
    /// The standard catalog at `revision`.
    pub(crate) fn standard(revision: u64) -> Result<Self> {
        let descriptors = standard_catalog().map_err(|error| {
            NodeApiError::invalid(format!("the standard catalog does not build: {error}"))
        })?;
        let names = descriptors
            .iter()
            .map(|descriptor| descriptor.name.as_str().to_owned())
            .collect();
        let descriptors = descriptors
            .into_iter()
            .map(|descriptor| facts::ResourceDescriptor {
                name: descriptor.name.as_str().to_owned(),
                unit: match descriptor.unit {
                    agentrun_scheduling::ResourceUnit::Millicores => {
                        facts::ResourceUnit::Millicores
                    }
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
        Ok(CatalogIndex {
            wire: facts::ResourceCatalog {
                revision,
                descriptors,
            },
            names,
        })
    }

    /// The catalog as the inventory carries it.
    pub(crate) fn wire(&self) -> &facts::ResourceCatalog {
        &self.wire
    }

    /// The occupancy of a charge by catalog ordinal, zeros left out.
    pub(crate) fn occupancy(&self, charge: &Charge) -> Result<Vec<(u32, u64)>> {
        let vector = charge.to_resource_vector().context(LaunchSnafu)?;
        let mut out = Vec::new();
        for (name, quantity) in vector.iter() {
            if quantity == 0 {
                continue;
            }
            let Some(ordinal) = self.names.iter().position(|known| known == name.as_str()) else {
                return Err(NodeApiError::invalid(format!(
                    "the catalog does not name {}",
                    name.as_str()
                )));
            };
            out.push((u32::try_from(ordinal).unwrap_or(u32::MAX), quantity));
        }
        out.sort_unstable();
        Ok(out)
    }

    /// The resource name of an ordinal.
    fn name(&self, ordinal: u32) -> &str {
        self.names.get(ordinal as usize).map_or("", String::as_str)
    }

    /// The section digest's hash of a tenant's holdings.
    pub(crate) fn tenant_hash(&self, tenant: &TenantId, held: &[(u32, u64)]) -> u64 {
        let mut named: Vec<(&str, u64)> = held
            .iter()
            .map(|(ordinal, quantity)| (self.name(*ordinal), *quantity))
            .collect();
        named.sort_unstable();
        tenant_entry_hash(tenant.as_str(), named)
    }
}

fn wire_occupancy(entries: &[(u32, u64)]) -> facts::OccupancyVector {
    facts::OccupancyVector {
        entries: entries
            .iter()
            .map(|(catalog_ordinal, quantity)| facts::OccupancyEntry {
                catalog_ordinal: *catalog_ordinal,
                quantity: *quantity,
            })
            .collect(),
    }
}

/// The node's state at one instant.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StateSnapshot {
    /// What the live rows commit, by catalog ordinal.
    pub committed: Vec<(u32, u64)>,
    /// What each tenant's live rows commit, by catalog ordinal.
    pub tenants: BTreeMap<TenantId, Vec<(u32, u64)>>,
    /// Host pressure.
    pub pressure: i32,
    /// The admission fence is closed for the operator's drain.
    pub draining: bool,
    /// The drain's progress.
    pub drain_progress: i32,
    /// The node's traffic is degraded: placement ranks the node last.
    pub traffic_degraded: bool,
    /// Running sandboxes.
    pub running: u64,
    /// Paused sandboxes.
    pub paused: u64,
    /// Sandboxes in a transition.
    pub inflight: u32,
    /// What live offers hold, by catalog ordinal.
    pub offered: Vec<(u32, u64)>,
    /// Wait tickets the placement actor holds.
    pub queued_tickets: u32,
    /// Live offers.
    pub live_offers: u32,
    /// The placement actor's queue revision.
    pub queue_revision: u64,
    /// The template holdings; none where the node states none.
    pub holdings: Option<Arc<Holdings>>,
    /// The checkpoints whose memory the node holds decoded, by artifact ID, and whether a guest
    /// maps it now.
    pub images: Vec<(String, bool)>,
    /// Warm stock by tenant and key.
    pub warm: BTreeMap<(TenantId, String), WarmCount>,
    /// The live mounts each provider holds, in the inventory's provider order.
    pub mounts: Vec<u32>,
    /// The remote process's provider inventory, while it is valid.
    pub range_provider: Option<facts::RangeProviderInventory>,
}

/// The warm stock of one tenant and key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WarmCount {
    /// Idle stock a take may move.
    pub ready: u64,
    /// Stock being built.
    pub creating: u64,
    /// How long the oldest idle stock has been ready, in seconds.
    pub oldest_ready_age_secs: Option<u64>,
}

/// What a snapshot reads beside the engine.
pub(crate) struct ReportSources<D: Driver + 'static> {
    pub(crate) actor: Option<Arc<agentrun_node::PlacementActor<D>>>,
    pub(crate) mount_plane: Option<Arc<agentrun_mounts::MountPlane>>,
    pub(crate) holdings: Option<Arc<TemplateHoldings>>,
    /// The pushed templates' startup checkpoints, which the holdings read.
    pub(crate) startups: Option<Arc<crate::startups::PushedStartups>>,
    /// The remote process's provider inventory and the node's peer endpoint.
    pub(crate) range_provider: Option<(
        Arc<crate::facts::ProviderInventorySource>,
        crate::settings::PeerEndpointSource,
    )>,
}

impl<D: Driver + 'static> ReportSources<D> {
    /// No source: the engine's own state only.
    pub(crate) fn none() -> Self {
        ReportSources {
            actor: None,
            mount_plane: None,
            holdings: None,
            startups: None,
            range_provider: None,
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

/// The warm stock of `engine` by tenant and key.
fn warm_counts<D: Driver + 'static>(engine: &Engine<D>) -> BTreeMap<(TenantId, String), WarmCount> {
    let stock = engine.warm_index();
    let now = now_ms();
    let mut oldest: BTreeMap<(TenantId, String), i64> = BTreeMap::new();
    for view in stock.list() {
        if view.claim.is_none() && view.held_for_offer.is_none() {
            let at = oldest
                .entry((view.tenant, view.key.clone()))
                .or_insert(view.ready_at_ms);
            *at = (*at).min(view.ready_at_ms);
        }
    }
    stock
        .counts()
        .into_iter()
        .filter(|(_, count)| count.ready + count.building > 0)
        .map(|(key, count)| {
            let age = oldest
                .get(&key)
                .map(|ready_at| u64::try_from(now.saturating_sub(*ready_at) / 1_000).unwrap_or(0));
            (
                key,
                WarmCount {
                    ready: count.ready as u64,
                    creating: count.building as u64,
                    oldest_ready_age_secs: age,
                },
            )
        })
        .collect()
}

/// The checkpoints whose memory the node holds decoded: those it sealed, each under its own
/// directory.
fn held_images<D: Driver + 'static>(engine: &Engine<D>) -> Result<Vec<(String, bool)>> {
    let rows = engine
        .store()
        .node()
        .read(|view| view.artifacts())
        .context(StoreSnafu)?;
    let mut images: Vec<(String, bool)> = rows
        .into_iter()
        .filter(|row| row.kind == CHECKPOINT_KIND || row.kind == SNAPSHOT_KIND)
        .map(|row| (row.artifact_id.to_string(), false))
        .collect();
    images.sort();
    images.dedup();
    Ok(images)
}

fn pressure(level: PressureLevel) -> facts::Pressure {
    match level {
        PressureLevel::Normal => facts::Pressure::Normal,
        PressureLevel::Elevated => facts::Pressure::Elevated,
        PressureLevel::High => facts::Pressure::High,
        PressureLevel::Critical => facts::Pressure::Critical,
    }
}

impl StateSnapshot {
    /// The state of `engine` now. It reads the ledger's policy and every live row: run it in the
    /// reads lane.
    pub fn of<D: Driver + 'static>(engine: &Engine<D>) -> Result<Self> {
        Self::read(engine, &CatalogIndex::standard(0)?)
    }

    pub(crate) fn read<D: Driver + 'static>(
        engine: &Engine<D>,
        catalog: &CatalogIndex,
    ) -> Result<Self> {
        Self::read_with(engine, catalog, &ReportSources::none())
    }

    /// The state of `engine` and of what `sources` read now.
    pub(crate) fn read_with<D: Driver + 'static>(
        engine: &Engine<D>,
        catalog: &CatalogIndex,
        sources: &ReportSources<D>,
    ) -> Result<Self> {
        let rows = engine.store().live_rows();
        let mut by_tenant: BTreeMap<TenantId, Charge> = BTreeMap::new();
        let mut total = Charge::ZERO;
        let (mut running, mut paused, mut inflight) = (0u64, 0u64, 0u32);
        engine.with_book(|book| {
            for row in &rows {
                let charge = book.charge_of(row);
                if let Some(sum) = total.checked_add(&charge) {
                    total = sum;
                }
                let held = by_tenant
                    .entry(row.record.tenant_id)
                    .or_insert(Charge::ZERO);
                if let Some(sum) = held.checked_add(&charge) {
                    *held = sum;
                }
                match row.state {
                    NodeState::Running => running += 1,
                    NodeState::Paused | NodeState::Archiving => paused += 1,
                    NodeState::Ended | NodeState::Warm | NodeState::Quarantined => {}
                    _ => inflight = inflight.saturating_add(1),
                }
            }
        });
        let mut tenants = BTreeMap::new();
        for (tenant, charge) in by_tenant {
            let held = catalog.occupancy(&charge)?;
            if !held.is_empty() {
                tenants.insert(tenant, held);
            }
        }
        let ledger = engine.ledger_view();
        let (queued_tickets, queue_revision) = sources.actor.as_ref().map_or((0, 0), |actor| {
            let (tickets, _) = actor.held();
            (tickets, actor.queue_revision())
        });
        let mounts = crate::facts::inventory::mount_providers(sources.mount_plane.as_deref())
            .into_iter()
            .map(|(_, _, held)| held)
            .collect();
        let range_provider = sources
            .range_provider
            .as_ref()
            .and_then(|(source, endpoint)| {
                let identity = engine.identity();
                crate::facts::provider::stated(
                    &source.read()?,
                    &endpoint.get()?,
                    format!("{}/{}", identity.node_id(), identity.instance()),
                    now_ms(),
                )
            });
        let fence = engine.fence();
        let progress = match engine.drain_progress() {
            DrainProgress::Open => facts::DrainProgress::Open,
            DrainProgress::Draining => facts::DrainProgress::Draining,
            DrainProgress::Empty => facts::DrainProgress::Empty,
        };
        Ok(StateSnapshot {
            committed: catalog.occupancy(&total)?,
            tenants,
            pressure: pressure(engine.pressure()) as i32,
            draining: fence.has(FenceReason::Drain),
            drain_progress: progress as i32,
            traffic_degraded: engine.traffic_degraded(),
            running,
            paused,
            inflight,
            offered: catalog.occupancy(&ledger.offered)?,
            queued_tickets: u32::try_from(queued_tickets).unwrap_or(u32::MAX),
            live_offers: u32::try_from(ledger.offers).unwrap_or(u32::MAX),
            queue_revision,
            holdings: sources.holdings.as_ref().map(|holdings| {
                holdings.read(engine, &|| {
                    sources
                        .startups
                        .as_ref()
                        .map(|startups| startups.by_template())
                        .unwrap_or_default()
                })
            }),
            images: held_images(engine)?,
            warm: warm_counts(engine),
            mounts,
            range_provider,
        })
    }
}

/// A snapshot as the node published it.
#[derive(Clone, Debug)]
pub(crate) struct Published {
    pub(crate) snapshot: Arc<StateSnapshot>,
    pub(crate) state_seq: u64,
    pub(crate) capacity_revision: u64,
    pub(crate) beat_seq: u64,
}

#[derive(Debug, Default)]
struct PublisherState {
    last: Option<Arc<StateSnapshot>>,
    state_seq: u64,
    capacity_revision: u64,
    beat_seq: u64,
}

/// The node's published state: `state_seq` rises with each snapshot that differs from the one
/// before, the capacity revision with each change of what the rows commit, and `beat_seq` with
/// every publication.
#[derive(Debug, Default)]
pub(crate) struct StatePublisher {
    state: Mutex<PublisherState>,
}

impl StatePublisher {
    /// Publishes a snapshot.
    pub(crate) fn publish(&self, snapshot: StateSnapshot) -> Published {
        let mut state = self.state.lock();
        state.beat_seq += 1;
        let changed = state.last.as_deref() != Some(&snapshot);
        if changed {
            let committed_moved = state
                .last
                .as_ref()
                .is_none_or(|last| last.committed != snapshot.committed);
            if committed_moved {
                state.capacity_revision += 1;
            }
            state.state_seq += 1;
            state.last = Some(Arc::new(snapshot));
        }
        Published {
            snapshot: state.last.clone().unwrap_or_default(),
            state_seq: state.state_seq,
            capacity_revision: state.capacity_revision,
            beat_seq: state.beat_seq,
        }
    }
}

impl StatePublisher {
    /// The capacity revision of the last publication.
    pub(crate) fn capacity_revision(&self) -> u64 {
        self.state.lock().capacity_revision
    }
}

/// A stream's tenant ordinals: bound on first use, introduced by the report or delta that first
/// uses them, cleared with a roster reset on both ends.
#[derive(Debug, Default)]
pub(crate) struct TenantOrdinals {
    bound: AHashMap<TenantId, u32>,
    next: u32,
    additions: Vec<facts::TenantDictEntry>,
}

impl TenantOrdinals {
    /// The ordinal of a tenant, binding a new one where the stream has none.
    pub(crate) fn ordinal(&mut self, tenant: TenantId) -> Result<u32> {
        if let Some(ordinal) = self.bound.get(&tenant) {
            return Ok(*ordinal);
        }
        if self.next >= TENANT_ORDINALS {
            return Err(NodeApiError::unsupported(
                "more tenants than one stream's dictionary holds",
            ));
        }
        let ordinal = self.next;
        self.next += 1;
        self.bound.insert(tenant, ordinal);
        self.additions.push(facts::TenantDictEntry {
            ordinal,
            tenant_id: tenant.to_string(),
        });
        Ok(ordinal)
    }

    /// The bindings not yet sent.
    pub(crate) fn take_additions(&mut self) -> Vec<facts::TenantDictEntry> {
        std::mem::take(&mut self.additions)
    }

    /// Forgets every binding.
    pub(crate) fn clear(&mut self) {
        self.bound.clear();
        self.next = 0;
        self.additions.clear();
    }
}

#[derive(Clone, Debug)]
struct Sent {
    state_seq: u64,
    capacity_revision: u64,
    snapshot: Arc<StateSnapshot>,
}

/// A stream's warm key ordinals: bound on first use, introduced by the report that first uses
/// them, cleared by a full report.
#[derive(Debug, Default)]
struct WarmKeyOrdinals {
    bound: AHashMap<String, u32>,
    next: u32,
    additions: Vec<facts::WarmKeyDictEntry>,
}

impl WarmKeyOrdinals {
    fn ordinal(&mut self, key: &str) -> Result<u32> {
        if let Some(ordinal) = self.bound.get(key) {
            return Ok(*ordinal);
        }
        if self.next >= WARM_KEY_ORDINALS {
            return Err(NodeApiError::unsupported(
                "more warm keys than one stream's dictionary holds",
            ));
        }
        let ordinal = self.next;
        self.next += 1;
        self.bound.insert(key.to_owned(), ordinal);
        self.additions.push(facts::WarmKeyDictEntry {
            ordinal,
            key: key.to_owned(),
        });
        Ok(ordinal)
    }

    fn clear(&mut self) {
        self.bound.clear();
        self.next = 0;
        self.additions.clear();
    }
}

/// One stream's encoder of state reports.
#[derive(Debug)]
pub(crate) struct StateEncoder {
    sections: BTreeSet<i32>,
    catalog: Arc<CatalogIndex>,
    last: Option<Sent>,
    warm_keys: WarmKeyOrdinals,
}

impl StateEncoder {
    /// An encoder of the sections a reader subscribed to.
    pub(crate) fn new(sections: impl IntoIterator<Item = i32>, catalog: Arc<CatalogIndex>) -> Self {
        StateEncoder {
            sections: sections.into_iter().collect(),
            catalog,
            last: None,
            warm_keys: WarmKeyOrdinals::default(),
        }
    }

    fn reads(&self, section: facts::StateSection) -> bool {
        self.sections.contains(&(section as i32))
    }

    /// The next report: a full one where nothing was sent or `full` asks it, otherwise the
    /// changes since the last report this stream sent.
    pub(crate) fn report(
        &mut self,
        published: &Published,
        full: bool,
        ordinals: &mut TenantOrdinals,
    ) -> Result<facts::StateReport> {
        let base = if full { None } else { self.last.clone() };
        let snapshot = &published.snapshot;
        let mut report = facts::StateReport {
            state_seq: published.state_seq.max(1),
            base_seq: base.as_ref().map_or(0, |sent| sent.state_seq.max(1)),
            beat_seq: published.beat_seq,
            ..facts::StateReport::default()
        };
        let unchanged = |pick: &dyn Fn(&StateSnapshot) -> bool| {
            base.as_ref().is_some_and(|sent| pick(&sent.snapshot))
        };
        if self.reads(facts::StateSection::Totals)
            && !(unchanged(&|old| {
                old.committed == snapshot.committed
                    && old.offered == snapshot.offered
                    && old.queued_tickets == snapshot.queued_tickets
                    && old.live_offers == snapshot.live_offers
                    && old.queue_revision == snapshot.queue_revision
            }) && base
                .as_ref()
                .is_some_and(|sent| sent.capacity_revision == published.capacity_revision))
        {
            report.totals = Some(facts::StateTotals {
                capacity_revision: published.capacity_revision,
                queue_revision: snapshot.queue_revision.saturating_add(1),
                committed: Some(wire_occupancy(&snapshot.committed)),
                offered: Some(wire_occupancy(&snapshot.offered)),
                queued_tickets: snapshot.queued_tickets,
                live_offers: snapshot.live_offers,
            });
        }
        if self.reads(facts::StateSection::Tenants) {
            report.tenants = self.tenants(base.as_ref(), snapshot, ordinals)?;
        }
        if self.reads(facts::StateSection::Host)
            && !unchanged(&|old| {
                old.pressure == snapshot.pressure
                    && old.draining == snapshot.draining
                    && old.drain_progress == snapshot.drain_progress
                    && old.traffic_degraded == snapshot.traffic_degraded
            })
        {
            report.host = Some(facts::HostState {
                pressure: snapshot.pressure,
                host_memory: None,
                traffic_degraded: snapshot.traffic_degraded,
                draining: snapshot.draining,
                drain_progress: snapshot.drain_progress,
            });
        }
        if self.reads(facts::StateSection::Counts)
            && !unchanged(&|old| {
                old.running == snapshot.running
                    && old.paused == snapshot.paused
                    && old.inflight == snapshot.inflight
            })
        {
            report.counts = Some(facts::SandboxCounts {
                running: snapshot.running,
                paused: snapshot.paused,
                inflight: snapshot.inflight,
            });
        }
        if self.reads(facts::StateSection::Holdings) {
            report.holdings = holdings_section(base.as_ref(), snapshot);
        }
        if self.reads(facts::StateSection::Images)
            && !unchanged(&|old| old.images == snapshot.images)
        {
            report.images = Some(facts::MemoryImages {
                images: snapshot
                    .images
                    .iter()
                    .map(|(checkpoint, mapped)| facts::MemoryImage {
                        checkpoint: checkpoint.clone(),
                        mapped: *mapped,
                    })
                    .collect(),
            });
        }
        if self.reads(facts::StateSection::Warm) {
            if base.is_none() {
                self.warm_keys.clear();
                report.warm_keys_reset = true;
            }
            report.warm = self.warm(base.as_ref(), snapshot, ordinals)?;
            report.warm_keys = std::mem::take(&mut self.warm_keys.additions);
        }
        // The inventory is stated whole at the first report and whenever it changes; a node with
        // none states the section empty, which withdraws its hints.
        if self.reads(facts::StateSection::RangeProvider)
            && (base.is_none() || !unchanged(&|old| old.range_provider == snapshot.range_provider))
        {
            report.range_provider = Some(facts::RangeProviderSection {
                inventory: snapshot.range_provider.clone(),
            });
        }
        if self.reads(facts::StateSection::Mounts)
            && !unchanged(&|old| old.mounts == snapshot.mounts)
        {
            report.mounts = Some(facts::MountsSection {
                counts: snapshot.mounts.clone(),
            });
        }
        report.tenant_dict = ordinals.take_additions();
        self.last = Some(Sent {
            state_seq: report.state_seq,
            capacity_revision: published.capacity_revision,
            snapshot: Arc::clone(snapshot),
        });
        Ok(report)
    }

    fn warm(
        &mut self,
        base: Option<&Sent>,
        snapshot: &StateSnapshot,
        ordinals: &mut TenantOrdinals,
    ) -> Result<Option<facts::WarmSection>> {
        let empty = BTreeMap::new();
        let before = base.map_or(&empty, |sent| &sent.snapshot.warm);
        if base.is_some() && *before == snapshot.warm {
            return Ok(None);
        }
        let mut section = facts::WarmSection::default();
        for ((tenant, key), count) in &snapshot.warm {
            if base.is_some() && before.get(&(*tenant, key.clone())) == Some(count) {
                continue;
            }
            section.upserts.push(facts::WarmStockEntry {
                tenant_ordinal: ordinals.ordinal(*tenant)?,
                key_ordinal: self.warm_keys.ordinal(key)?,
                ready: count.ready,
                creating: count.creating,
                oldest_ready_age_secs: count.oldest_ready_age_secs,
            });
        }
        for (tenant, key) in before.keys() {
            if !snapshot.warm.contains_key(&(*tenant, key.clone())) {
                section.removed.push(facts::WarmStockRef {
                    tenant_ordinal: ordinals.ordinal(*tenant)?,
                    key_ordinal: self.warm_keys.ordinal(key)?,
                });
            }
        }
        section.digest = snapshot
            .warm
            .iter()
            .fold(0u64, |digest, ((tenant, key), count)| {
                digest.wrapping_add(warm_entry_hash(
                    tenant.as_str(),
                    key,
                    count.ready,
                    count.creating,
                    count.oldest_ready_age_secs,
                ))
            });
        Ok(Some(section))
    }

    fn tenants(
        &self,
        base: Option<&Sent>,
        snapshot: &StateSnapshot,
        ordinals: &mut TenantOrdinals,
    ) -> Result<Option<facts::TenantSection>> {
        let empty = BTreeMap::new();
        let before = base.map_or(&empty, |sent| &sent.snapshot.tenants);
        if base.is_some() && *before == snapshot.tenants {
            return Ok(None);
        }
        let mut section = facts::TenantSection::default();
        for (tenant, held) in &snapshot.tenants {
            if before.get(tenant) == Some(held) && base.is_some() {
                continue;
            }
            section.upserts.push(facts::TenantOccupancy {
                tenant_ordinal: ordinals.ordinal(*tenant)?,
                held: Some(wire_occupancy(held)),
            });
        }
        for tenant in before.keys() {
            if !snapshot.tenants.contains_key(tenant) {
                section.removed.push(ordinals.ordinal(*tenant)?);
            }
        }
        section.digest = snapshot
            .tenants
            .iter()
            .fold(0u64, |digest, (tenant, held)| {
                digest.wrapping_add(self.catalog.tenant_hash(tenant, held))
            });
        Ok(Some(section))
    }
}

/// The holdings section against what the stream sent last: none where it did not change; in a
/// full report every holding the node states.
fn holdings_section(
    base: Option<&Sent>,
    snapshot: &StateSnapshot,
) -> Option<facts::HoldingsSection> {
    let now = snapshot.holdings.as_deref()?;
    let empty = Holdings::default();
    let before = base.and_then(|sent| sent.snapshot.holdings.as_deref());
    if before == Some(now) {
        return None;
    }
    let before = before.unwrap_or(&empty);
    let full = base.is_none();
    let mut section = facts::HoldingsSection {
        revision: now.revision,
        ..facts::HoldingsSection::default()
    };
    for (template, holding) in &now.templates {
        if !full && before.templates.get(template) == Some(holding) {
            continue;
        }
        let flag = |bit: u8| holding.readiness & bit != 0;
        section.upserts.push(facts::TemplateHolding {
            template: template.clone(),
            identity_digest: holding.identity_digest.clone(),
            head: flag(1),
            encoded: flag(2),
            realized: flag(4),
            hot: flag(8),
            flat_disk: flag(16),
            flat_memory: flag(32),
        });
    }
    if !full {
        section.removed = before
            .templates
            .keys()
            .filter(|template| !now.templates.contains_key(*template))
            .cloned()
            .collect();
    }
    section.digest = now
        .templates
        .iter()
        .fold(0u64, |digest, (template, holding)| {
            digest.wrapping_add(holding_entry_hash(
                template,
                &holding.identity_digest,
                holding.readiness,
            ))
        });
    Some(section)
}

#[cfg(test)]
#[path = "report.test.rs"]
mod tests;
