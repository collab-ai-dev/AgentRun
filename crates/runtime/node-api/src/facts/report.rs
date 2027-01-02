//! State reports: the node's state at one instant ([`StateSnapshot`]), and each stream's encoder
//! of full and change reports against what it sent last ([`StateEncoder`]), with the stream's
//! tenant ordinals ([`TenantOrdinals`]).
//!
//! A snapshot is built in two parts. What placement moves (the room held, by tenant, and
//! offered, the host's standing, the tickets and offers, the warm stock) is read from memory,
//! the room under one hold of the ledger, so its totals never disagree. What the node holds
//! ([`Vitals`]: the templates, the decoded checkpoints, the live mounts, the range provider's
//! inventory, the free disk) is read from files and the node database, at each beat. A part that did not change
//! is the same shared value in the next snapshot, so a stream finds a change by comparing
//! pointers first, and the digests are computed once for every stream.
//!
//! The network is not measured and is never sent; the range provider's inventory is the remote
//! process's, so the section is stated absent (the node hints nothing) in a full report.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use agentrun_fact_wire::digest::{holding_entry_hash, tenant_entry_hash, warm_entry_hash};
use agentrun_fact_wire::limits::IMAGES;
use agentrun_fact_wire::node::v1 as facts;
use agentrun_fact_wire::{TENANT_ORDINALS, WARM_KEY_ORDINALS};
use agentrun_identity::TenantId;
use agentrun_launch::{Charge, PressureLevel};
use agentrun_node::{
    CHECKPOINT_KIND, DrainProgress, Engine, HostStanding, METRICS, ReportKind, RoomStanding,
    SNAPSHOT_KIND, StockClaim,
};
use agentrun_placement_actor::PlacementActor;
use agentrun_scheduling::{SharedMap, standard_catalog};
use agentrun_vmm_driver::{Driver, StockDepth};
use ahash::AHashMap;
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

/// What one tenant holds, as the reports state it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TenantHeld {
    charge: Charge,
    /// The charge by catalog ordinal.
    held: Arc<[(u32, u64)]>,
    /// The entry's part of the section's digest.
    hash: u64,
}

/// What the tenants hold. Two states share the entries that did not change between them, so a
/// state and each stream's difference from what it sent last cost what moved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tenants {
    held: SharedMap<TenantId, TenantHeld>,
    digest: u64,
}

impl Tenants {
    /// What `tenants` hold; those that hold what they held in `before` are its entries.
    fn next(
        before: &Arc<Tenants>,
        tenants: &[(TenantId, Charge)],
        catalog: &CatalogIndex,
    ) -> Result<Arc<Self>> {
        let mut next = Tenants::clone(before);
        let mut holding = 0;
        for (tenant, charge) in tenants {
            if next
                .held
                .get(tenant)
                .is_some_and(|entry| entry.charge == *charge)
            {
                holding += 1;
                continue;
            }
            let occupancy = catalog.occupancy(charge)?;
            if occupancy.is_empty() {
                next.drop_entry(tenant);
                continue;
            }
            holding += 1;
            let entry = TenantHeld {
                charge: *charge,
                hash: catalog.tenant_hash(tenant, &occupancy),
                held: occupancy.into(),
            };
            next.digest = next.digest.wrapping_add(entry.hash);
            if let Some(old) = next.held.insert(*tenant, entry) {
                next.digest = next.digest.wrapping_sub(old.hash);
            }
        }
        if next.held.len() != holding {
            let named: BTreeSet<&TenantId> = tenants.iter().map(|(tenant, _)| tenant).collect();
            let left: Vec<TenantId> = next
                .held
                .keys()
                .filter(|tenant| !named.contains(tenant))
                .copied()
                .collect();
            for tenant in &left {
                next.drop_entry(tenant);
            }
        }
        if next.held.is(&before.held) {
            return Ok(Arc::clone(before));
        }
        Ok(Arc::new(next))
    }

    fn drop_entry(&mut self, tenant: &TenantId) {
        if let Some(old) = self.held.remove(tenant) {
            self.digest = self.digest.wrapping_sub(old.hash);
        }
    }
}

/// The warm stock by tenant and key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Warm {
    stock: BTreeMap<(TenantId, String), WarmCount>,
    digest: u64,
}

impl Warm {
    pub(crate) fn of(stock: BTreeMap<(TenantId, String), WarmCount>) -> Self {
        let digest = stock.iter().fold(0u64, |digest, ((tenant, key), count)| {
            digest.wrapping_add(warm_entry_hash(
                tenant.as_str(),
                key,
                count.ready,
                count.creating,
                count.oldest_ready_age_secs,
            ))
        });
        Warm { stock, digest }
    }

    /// The warm stock of `engine` now.
    pub(crate) fn read<D: Driver + 'static>(engine: &Engine<D>) -> Self {
        Warm::of(warm_counts(engine))
    }
}

/// Free disk is stated rounded down to this many bytes: a node that writes a little at each beat
/// says nothing new.
const DISK_STEP: u64 = 64 << 20;

/// What the node holds, read at each beat.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Vitals {
    /// The template holdings; none where the node states none.
    pub(crate) holdings: Option<Arc<Holdings>>,
    /// The holdings section's digest.
    holdings_digest: u64,
    /// The checkpoints whose memory the node holds decoded, by artifact ID, and whether a guest
    /// maps it now.
    pub(crate) images: Vec<(String, bool)>,
    /// The live mounts each provider holds, in the inventory's provider order.
    pub(crate) mounts: Vec<u32>,
    /// The remote process's provider inventory, while it is valid.
    pub(crate) range_provider: Option<facts::RangeProviderInventory>,
    /// The disk the node may still write, in steps of [`DISK_STEP`]; none where its disks are not
    /// measured.
    pub(crate) disk: Option<facts::DiskState>,
    /// How busy the host's CPUs are. It is read with the rest at the beat and kept between, so that
    /// a share that moves all the time makes no report of its own; and it is no part of the room,
    /// whose revision a scheduler forgets its refusals by.
    pub(crate) cpu: Option<facts::HostCpu>,
    /// How full the stocks for the next starts are. Read at the beat as the CPUs are, and in quarters,
    /// so that a node whose stocks are kept full says nothing of the starts that take from them.
    pub(crate) stocks: Option<facts::StartStocks>,
}

/// `depth` in quarters of what the stock keeps ready, rounded up.
fn quarters(depth: StockDepth) -> u32 {
    let wanted = depth.wanted.max(1);
    count((depth.ready.min(wanted) * 4).div_ceil(wanted))
}

impl Vitals {
    pub(crate) fn of(
        holdings: Option<Arc<Holdings>>,
        images: Vec<(String, bool)>,
        mounts: Vec<u32>,
        range_provider: Option<facts::RangeProviderInventory>,
    ) -> Self {
        let holdings_digest = holdings.as_ref().map_or(0, |holdings| {
            holdings
                .templates
                .iter()
                .fold(0u64, |digest, (template, holding)| {
                    digest.wrapping_add(holding_entry_hash(
                        template,
                        &holding.identity_digest,
                        holding.readiness,
                    ))
                })
        });
        Vitals {
            holdings,
            holdings_digest,
            images,
            mounts,
            range_provider,
            disk: None,
            cpu: None,
            stocks: None,
        }
    }

    /// Reads what `engine` and `sources` hold now. It reads files and the node database: run it
    /// in the reads lane.
    pub(crate) fn read<D: Driver + 'static>(
        engine: &Engine<D>,
        sources: &ReportSources,
    ) -> Result<Self> {
        let holdings = sources.holdings.as_ref().map(|holdings| {
            holdings.read(engine, &|| {
                sources
                    .startups
                    .as_ref()
                    .map(|startups| startups.by_template())
                    .unwrap_or_default()
            })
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
        let stated = |bytes: u64| bytes - bytes % DISK_STEP;
        let (processes, slots) = engine.start_stocks();
        Ok(Vitals {
            disk: engine.free_disk().map(|free| facts::DiskState {
                free_sandbox_bytes: stated(free.sandbox_bytes),
                free_artifact_bytes: stated(free.artifact_bytes),
            }),
            cpu: engine.host_cpu().map(|cpu| facts::HostCpu {
                cpus: cpu.cpus,
                busy_64ths: u32::try_from(u64::from(cpu.busy_ppm) * 64 / 1_000_000).unwrap_or(64),
                threads_per_core: cpu.threads_per_core,
            }),
            stocks: (processes.is_some() || slots.is_some()).then(|| facts::StartStocks {
                processes_4ths: processes.map(quarters),
                slots_4ths: slots.map(quarters),
            }),
            ..Vitals::of(holdings, held_images(engine)?, mounts, range_provider)
        })
    }
}

/// The node's state at one instant.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct StateSnapshot {
    /// The room held and offered with its capacity revision, and the queue with its own.
    pub(crate) totals: facts::StateTotals,
    /// What each tenant holds.
    pub(crate) tenants: Arc<Tenants>,
    /// The host's pressure, memory and CPUs, the drain and the traffic.
    pub(crate) host: facts::HostState,
    /// The sandboxes by what they do.
    pub(crate) counts: facts::SandboxCounts,
    /// The warm stock.
    pub(crate) warm: Arc<Warm>,
    /// What the node holds.
    pub(crate) vitals: Arc<Vitals>,
}

fn count(of: usize) -> u32 {
    u32::try_from(of).unwrap_or(u32::MAX)
}

impl StateSnapshot {
    /// The state of `engine` and `actor` now, beside `warm` and `vitals`. It reads memory only;
    /// what did not change since `before` is shared with it.
    pub(crate) fn read<D: Driver + 'static>(
        engine: &Engine<D>,
        actor: &PlacementActor<Engine<D>>,
        catalog: &CatalogIndex,
        before: &StateSnapshot,
        warm: Arc<Warm>,
        vitals: Arc<Vitals>,
    ) -> Result<Self> {
        let queue = actor.queue();
        let (host, room) = engine.node_standing(actor.stopped());
        Self::of(
            queue,
            &host,
            &room,
            engine.drain_progress(),
            catalog,
            before,
            warm,
            vitals,
        )
    }

    /// The state of a node with this queue, host and room; what did not change since `before` is
    /// shared with it.
    #[expect(
        clippy::too_many_arguments,
        reason = "the parts of one state, each read from its own owner"
    )]
    pub(crate) fn of(
        (queue_revision, tickets, offers): (u64, usize, usize),
        host: &HostStanding,
        room: &RoomStanding,
        progress: DrainProgress,
        catalog: &CatalogIndex,
        before: &StateSnapshot,
        warm: Arc<Warm>,
        vitals: Arc<Vitals>,
    ) -> Result<Self> {
        let progress = match progress {
            DrainProgress::Open => facts::DrainProgress::Open,
            DrainProgress::Draining => facts::DrainProgress::Draining,
            DrainProgress::Empty => facts::DrainProgress::Empty,
        };
        let held = room.view.held().unwrap_or(room.view.ceiling);
        Ok(StateSnapshot {
            totals: facts::StateTotals {
                capacity_revision: room.revision,
                queue_revision,
                committed: Some(wire_occupancy(&catalog.occupancy(&held)?)),
                offered: Some(wire_occupancy(&catalog.occupancy(&room.view.offered)?)),
                queued_tickets: count(tickets),
                live_offers: count(offers),
            },
            tenants: Tenants::next(&before.tenants, &room.tenants, catalog)?,
            host: facts::HostState {
                pressure: pressure(host.pressure) as i32,
                host_memory: host.memory.map(|(total_mib, used_mib)| facts::HostMemory {
                    total_mib,
                    used_mib,
                }),
                traffic_degraded: host.traffic_degraded,
                draining: host.draining,
                drain_progress: progress as i32,
                host_cpu: vitals.cpu,
                start_stocks: vitals.stocks,
            },
            counts: facts::SandboxCounts {
                running: room.rows.running as u64,
                paused: room.rows.paused as u64,
                inflight: count(room.rows.moving + room.view.accepts),
            },
            warm,
            vitals,
        })
    }
}

/// A snapshot as the node published it.
#[derive(Clone, Debug)]
pub(crate) struct Published {
    pub(crate) snapshot: Arc<StateSnapshot>,
    /// Rises with each snapshot that differs from the one before.
    pub(crate) state_seq: u64,
    /// Rises with each beat.
    pub(crate) beat_seq: u64,
}

/// The warm stock of one tenant and key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct WarmCount {
    /// Idle stock a take may move.
    pub(crate) ready: u64,
    /// Stock being built.
    pub(crate) creating: u64,
    /// How long the oldest idle stock has been ready, in seconds.
    pub(crate) oldest_ready_age_secs: Option<u64>,
}

/// What the vitals are read from beside the engine.
#[derive(Default)]
pub(crate) struct ReportSources {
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
        let is_idle = matches!(view.claim, None | Some(StockClaim::Probe));
        if is_idle && view.held_for_offer.is_none() {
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

/// The checkpoints whose memory the node holds decoded, by ID, and whether an execution maps it:
/// those with a flat image, the one restored last first, then those the node sealed, each under
/// its own directory. Of more than a node may state, the first.
fn held_images<D: Driver + 'static>(engine: &Engine<D>) -> Result<Vec<(String, bool)>> {
    let rows = engine
        .store()
        .node()
        .read(|view| view.artifacts())
        .context(StoreSnafu)?;
    let mut sealed: Vec<_> = rows
        .into_iter()
        .filter(|row| row.kind == CHECKPOINT_KIND || row.kind == SNAPSHOT_KIND)
        .map(|row| (Reverse(row.created_at_ms), row.artifact_id))
        .collect();
    sealed.sort_unstable();
    let decoded = engine.decoded_checkpoints();
    Ok(first_images(
        decoded
            .into_iter()
            .map(|(artifact, mapped)| (artifact.to_string(), mapped))
            .chain(
                sealed
                    .into_iter()
                    .map(|(_, artifact)| (artifact.to_string(), false)),
            ),
    ))
}

/// The first [`IMAGES`] checkpoints of `held`, each once, by ID.
fn first_images(held: impl IntoIterator<Item = (String, bool)>) -> Vec<(String, bool)> {
    let mut images = std::collections::BTreeMap::new();
    for (artifact, mapped) in held {
        if images.len() == IMAGES {
            break;
        }
        images.entry(artifact).or_insert(mapped);
    }
    images.into_iter().collect()
}

fn pressure(level: PressureLevel) -> facts::Pressure {
    match level {
        PressureLevel::Normal => facts::Pressure::Normal,
        PressureLevel::Elevated => facts::Pressure::Elevated,
        PressureLevel::High => facts::Pressure::High,
        PressureLevel::Critical => facts::Pressure::Critical,
    }
}

/// A stream's tenant ordinals: bound on first use, introduced by the report or delta that first
/// uses them, cleared on both ends with a roster reset or with a full report that says so.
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
    last: Option<Sent>,
    warm_keys: WarmKeyOrdinals,
}

impl StateEncoder {
    /// An encoder of the sections a reader subscribed to.
    pub(crate) fn new(sections: impl IntoIterator<Item = i32>) -> Self {
        StateEncoder {
            sections: sections.into_iter().collect(),
            last: None,
            warm_keys: WarmKeyOrdinals::default(),
        }
    }

    fn reads(&self, section: facts::StateSection) -> bool {
        self.sections.contains(&(section as i32))
    }

    /// The next report: a full one where nothing was sent or `full` asks it, otherwise the
    /// changes since the last report this stream sent.
    ///
    /// A stream binds an ordinal to every tenant and key it ever named. Where none is left, both
    /// dictionaries start again with a full report; what a fresh one cannot hold is an error.
    pub(crate) fn report(
        &mut self,
        published: &Published,
        full: bool,
        ordinals: &mut TenantOrdinals,
    ) -> Result<facts::StateReport> {
        let report = match self.encode(published, full, ordinals) {
            Ok(report) => report,
            Err(_) => {
                ordinals.clear();
                self.warm_keys.clear();
                facts::StateReport {
                    tenants_reset: true,
                    ..self.encode(published, true, ordinals)?
                }
            }
        };
        let kind = if report.base_seq == 0 {
            ReportKind::Full
        } else {
            ReportKind::Change
        };
        METRICS
            .stream_report_bytes
            .with(kind)
            .observe(prost::Message::encoded_len(&report) as u64);
        Ok(report)
    }

    fn encode(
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
        let old = base.as_ref().map(|sent| &*sent.snapshot);
        if self.reads(facts::StateSection::Totals)
            && old.is_none_or(|old| old.totals != snapshot.totals)
        {
            report.totals = Some(snapshot.totals.clone());
        }
        if self.reads(facts::StateSection::Tenants) {
            report.tenants = tenants_section(old, snapshot, ordinals)?;
        }
        if self.reads(facts::StateSection::Host) && old.is_none_or(|old| old.host != snapshot.host)
        {
            report.host = Some(snapshot.host);
        }
        if self.reads(facts::StateSection::Counts)
            && old.is_none_or(|old| old.counts != snapshot.counts)
        {
            report.counts = Some(snapshot.counts);
        }
        if self.reads(facts::StateSection::Warm) {
            if base.is_none() {
                self.warm_keys.clear();
                report.warm_keys_reset = true;
            }
            report.warm = self.warm(old, snapshot, ordinals)?;
            report.warm_keys = std::mem::take(&mut self.warm_keys.additions);
        }
        let now = &snapshot.vitals;
        let held = old.map(|old| &old.vitals);
        if held.is_none_or(|held| !Arc::ptr_eq(held, now)) {
            if self.reads(facts::StateSection::Holdings) {
                report.holdings = holdings_section(held.map(|held| &**held), now);
            }
            if self.reads(facts::StateSection::Images)
                && held.is_none_or(|held| held.images != now.images)
            {
                report.images = Some(facts::MemoryImages {
                    images: now
                        .images
                        .iter()
                        .map(|(checkpoint, mapped)| facts::MemoryImage {
                            checkpoint: checkpoint.clone(),
                            mapped: *mapped,
                        })
                        .collect(),
                });
            }
            // The inventory is stated whole at the first report and whenever it changes; a node
            // with none states the section empty, which withdraws its hints.
            if self.reads(facts::StateSection::RangeProvider)
                && held.is_none_or(|held| held.range_provider != now.range_provider)
            {
                report.range_provider = Some(facts::RangeProviderSection {
                    inventory: now.range_provider.clone(),
                });
            }
            if self.reads(facts::StateSection::Disk)
                && held.is_none_or(|held| held.disk != now.disk)
            {
                report.disk = now.disk;
            }
            if self.reads(facts::StateSection::Mounts)
                && held.is_none_or(|held| held.mounts != now.mounts)
            {
                report.mounts = Some(facts::MountsSection {
                    counts: now.mounts.clone(),
                });
            }
        }
        report.tenant_dict = ordinals.take_additions();
        self.last = Some(Sent {
            state_seq: report.state_seq,
            snapshot: Arc::clone(snapshot),
        });
        Ok(report)
    }

    fn warm(
        &mut self,
        old: Option<&StateSnapshot>,
        snapshot: &StateSnapshot,
        ordinals: &mut TenantOrdinals,
    ) -> Result<Option<facts::WarmSection>> {
        let now = &snapshot.warm;
        if old.is_some_and(|old| Arc::ptr_eq(&old.warm, now) || old.warm == *now) {
            return Ok(None);
        }
        let empty = BTreeMap::new();
        let before = old.map_or(&empty, |old| &old.warm.stock);
        let mut section = facts::WarmSection {
            digest: now.digest,
            ..facts::WarmSection::default()
        };
        for (entry, count) in &now.stock {
            if before.get(entry) == Some(count) {
                continue;
            }
            section.upserts.push(facts::WarmStockEntry {
                tenant_ordinal: ordinals.ordinal(entry.0)?,
                key_ordinal: self.warm_keys.ordinal(&entry.1)?,
                ready: count.ready,
                creating: count.creating,
                oldest_ready_age_secs: count.oldest_ready_age_secs,
            });
        }
        for entry in before.keys() {
            if !now.stock.contains_key(entry) {
                section.removed.push(facts::WarmStockRef {
                    tenant_ordinal: ordinals.ordinal(entry.0)?,
                    key_ordinal: self.warm_keys.ordinal(&entry.1)?,
                });
            }
        }
        Ok(Some(section))
    }
}

/// The tenants section against what the stream sent last: none where it did not change.
fn tenants_section(
    old: Option<&StateSnapshot>,
    snapshot: &StateSnapshot,
    ordinals: &mut TenantOrdinals,
) -> Result<Option<facts::TenantSection>> {
    let now = &snapshot.tenants;
    let empty = SharedMap::new();
    let before = old.map_or(&empty, |old| &old.tenants.held);
    let changes = SharedMap::changes(before, &now.held);
    if old.is_some() && changes.is_empty() {
        return Ok(None);
    }
    let mut section = facts::TenantSection {
        digest: now.digest,
        ..facts::TenantSection::default()
    };
    for change in &changes {
        if let Some(entry) = change.after {
            section.upserts.push(facts::TenantOccupancy {
                tenant_ordinal: ordinals.ordinal(*change.key)?,
                held: Some(wire_occupancy(&entry.held)),
            });
        }
    }
    for change in &changes {
        if change.after.is_none() {
            section.removed.push(ordinals.ordinal(*change.key)?);
        }
    }
    Ok(Some(section))
}

/// The holdings section against what the stream sent last: none where it did not change; in a
/// full report every holding the node states.
fn holdings_section(old: Option<&Vitals>, vitals: &Vitals) -> Option<facts::HoldingsSection> {
    let now = vitals.holdings.as_deref()?;
    let empty = Holdings::default();
    let before = old.and_then(|old| old.holdings.as_deref());
    if before == Some(now) {
        return None;
    }
    let before = before.unwrap_or(&empty);
    let full = old.is_none();
    let mut section = facts::HoldingsSection {
        revision: now.revision,
        digest: vitals.holdings_digest,
        cut: now.cut,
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
    Some(section)
}

#[cfg(test)]
#[path = "report.test.rs"]
mod tests;
