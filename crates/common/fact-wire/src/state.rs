//! A node's state as a consumer applies its reports.
//!
//! A full report (`base_seq` 0) replaces the state. A change report applies only to the state
//! its `base_seq` names; a report whose base is not the state held, whose digest differs after a
//! section applies, or that removes an entry not held is a **gap**: nothing of it is applied,
//! and the reader asks for a full report while it keeps placing with the last state. A malformed
//! report, or one naming an ordinal the stream never bound, ends the stream. A section is
//! applied whole or by its upserts and removals; each keyed section's digest is moved by the
//! entries the report names, never recomputed over the whole map.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::node::v1 as facts;
use agentrun_identity::{ArtifactId, TenantId};
use agentrun_scheduling::{
    Holding, HoldingFlags, HostCpu, HostMemory, PressureLevel, ResourceName, ResourceVector,
    SharedMap, StartStocks, StockKey, WarmKeyText, WarmStock,
};
use snafu::ResultExt;

use crate::alike::TEXTS;
use crate::dictionary::{TenantDictionary, WarmKeyDictionary};
use crate::digest::{holding_entry_hash, readiness_byte, tenant_entry_hash, warm_entry_hash};
use crate::error::{Result, SchedulingSnafu, malformed};
use crate::held::{Held, Row};
use crate::inventory::Catalog;
use crate::limits;
use crate::provider::RangeProvider;

/// The totals section: revisions, committed and offered room, tickets and offers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// The capacity revision.
    pub capacity_revision: u64,
    /// The queue revision.
    pub queue_revision: u64,
    /// Room charged to sandboxes.
    pub committed: ResourceVector,
    /// Room held for live offers.
    pub offered: ResourceVector,
    /// Tickets queued.
    pub queued_tickets: u32,
    /// Offers live.
    pub live_offers: u32,
}

/// Where a node's drain stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DrainProgress {
    /// Not draining.
    #[default]
    Open,
    /// Draining.
    Draining,
    /// Drained.
    Empty,
}

/// The host section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Host {
    /// Host pressure.
    pub pressure: PressureLevel,
    /// Measured host memory.
    pub host_memory: Option<HostMemory>,
    /// How busy the host's CPUs are; none from a node that does not tell.
    pub host_cpu: Option<HostCpu>,
    /// How full its stocks for the next starts are; none from a node that does not tell.
    pub start_stocks: Option<StartStocks>,
    /// The network is degraded.
    pub traffic_degraded: bool,
    /// The node drains.
    pub draining: bool,
    /// How far the drain is.
    pub drain_progress: DrainProgress,
}

/// The counts section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Running sandboxes.
    pub running: u64,
    /// Paused sandboxes.
    pub paused: u64,
    /// Starts in flight.
    pub inflight: u32,
}

/// The holdings section.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Holdings {
    /// The holdings revision.
    pub revision: u64,
    /// The templates held, by reference.
    pub templates: SharedMap<Arc<str>, Holding>,
    /// The node holds more than it may state: one it does not name may be held.
    pub cut: bool,
    digest: u64,
}

/// The disk section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Disk {
    /// Free bytes of the sandbox tree.
    pub free_sandbox_bytes: u64,
    /// Free bytes of the artifact tree.
    pub free_artifact_bytes: u64,
}

/// A node's applied state. A copy shares every section with it: what a reader hands on costs a
/// few pointers, whatever the node holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeState {
    initialized: bool,
    state_seq: u64,
    beat_seq: u64,
    totals: Option<Totals>,
    /// What the quantities of the tenants' rows are of.
    columns: Arc<[ResourceName]>,
    tenants: SharedMap<TenantId, Row>,
    tenants_digest: u64,
    /// What the tenants hold together; none where the sum does not fit.
    held: Option<Row>,
    host: Option<Host>,
    counts: Option<Counts>,
    holdings: Option<Holdings>,
    images: Option<Arc<BTreeMap<ArtifactId, bool>>>,
    warm: SharedMap<StockKey, WarmStock>,
    warm_digest: u64,
    disk: Option<Disk>,
    range_provider: Option<Arc<RangeProvider>>,
    mounts: Option<Arc<[u32]>>,
}

/// Why a report did not apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gap {
    /// It builds on a state the consumer does not hold.
    Base(&'static str),
    /// A section's digest differs once its entries are in.
    Digest(&'static str),
    /// It removes an entry the consumer does not hold, or names one twice.
    Entry(&'static str),
}

impl std::fmt::Display for Gap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Gap::Base(why) | Gap::Digest(why) | Gap::Entry(why)) = self;
        f.write_str(why)
    }
}

/// What applying a report did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportOutcome {
    /// The report applied.
    Applied(Changes),
    /// A gap: nothing applied; the reader asks for a full report.
    Gap(Gap),
}

/// What an applied report changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The report was full.
    pub full: bool,
    /// Any section other than the tenants changed.
    pub sections: bool,
}

/// The dictionaries of one stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dictionaries {
    /// Tenant ordinals.
    pub tenants: TenantDictionary,
    /// Warm key ordinals.
    pub warm_keys: WarmKeyDictionary,
}

impl Default for Dictionaries {
    fn default() -> Self {
        Dictionaries {
            tenants: TenantDictionary::tenants(),
            warm_keys: WarmKeyDictionary::warm_keys(),
        }
    }
}

fn pressure(value: i32) -> Result<PressureLevel> {
    match facts::Pressure::try_from(value) {
        Ok(facts::Pressure::Normal) => Ok(PressureLevel::Normal),
        Ok(facts::Pressure::Elevated) => Ok(PressureLevel::Elevated),
        Ok(facts::Pressure::High) => Ok(PressureLevel::High),
        Ok(facts::Pressure::Critical) => Ok(PressureLevel::Critical),
        _ => malformed("host state", "an unknown pressure"),
    }
}

fn drain_progress(value: i32) -> Result<DrainProgress> {
    match facts::DrainProgress::try_from(value) {
        Ok(facts::DrainProgress::Open) => Ok(DrainProgress::Open),
        Ok(facts::DrainProgress::Draining) => Ok(DrainProgress::Draining),
        Ok(facts::DrainProgress::Empty) => Ok(DrainProgress::Empty),
        _ => malformed("host state", "an unknown drain progress"),
    }
}

fn host(wire: &facts::HostState) -> Result<Host> {
    Ok(Host {
        pressure: pressure(wire.pressure)?,
        host_memory: wire.host_memory.map(|memory| HostMemory {
            total_mib: memory.total_mib,
            used_mib: memory.used_mib,
        }),
        host_cpu: wire.host_cpu.map(|cpu| HostCpu {
            busy_64ths: cpu.busy_64ths,
            threads_per_core: cpu.threads_per_core,
        }),
        start_stocks: wire.start_stocks.map(|stocks| StartStocks {
            processes_4ths: stocks.processes_4ths,
            slots_4ths: stocks.slots_4ths,
        }),
        traffic_degraded: wire.traffic_degraded,
        draining: wire.draining,
        drain_progress: drain_progress(wire.drain_progress)?,
    })
}

fn totals(wire: &facts::StateTotals, catalog: &Catalog) -> Result<Totals> {
    Ok(Totals {
        capacity_revision: wire.capacity_revision,
        queue_revision: wire.queue_revision,
        committed: catalog.vector(wire.committed.as_ref())?,
        offered: catalog.vector(wire.offered.as_ref())?,
        queued_tickets: wire.queued_tickets,
        live_offers: wire.live_offers,
    })
}

fn tenant_hash(tenant: &TenantId, held: Held<'_>) -> u64 {
    tenant_entry_hash(
        tenant.as_str(),
        held.iter()
            .map(|(name, quantity)| (name.as_str(), quantity)),
    )
}

fn holding(wire: &facts::TemplateHolding) -> Holding {
    let flags = HoldingFlags {
        head: wire.head,
        encoded: wire.encoded,
        realized: wire.realized,
        hot: wire.hot,
        flat_disk: wire.flat_disk,
        flat_memory: wire.flat_memory,
    };
    let readiness = readiness_byte(
        flags.head,
        flags.encoded,
        flags.realized,
        flags.hot,
        flags.flat_disk,
        flags.flat_memory,
    );
    Holding {
        hash: holding_entry_hash(&wire.template, &wire.identity_digest, readiness),
        flags,
    }
}

fn warm_hash(key: &StockKey, stock: &WarmStock) -> u64 {
    warm_entry_hash(
        key.0.as_str(),
        key.1.as_str(),
        stock.ready,
        stock.creating,
        stock.oldest_ready_age_secs,
    )
}

fn images(wire: &facts::MemoryImages) -> Result<BTreeMap<ArtifactId, bool>> {
    limits::within("memory images", wire.images.len(), limits::IMAGES)?;
    wire.images
        .iter()
        .map(|image| {
            ArtifactId::parse(&image.checkpoint)
                .map(|id| (id, image.mapped))
                .or_else(|_| malformed("memory images", "a checkpoint that is not an artifact ID"))
        })
        .collect()
}

/// The staged change of one keyed section: what it upserts and removes, and the digest after.
struct Staged<K, V> {
    upserts: Vec<(K, V)>,
    removed: Vec<K>,
}

impl NodeState {
    /// An empty state: no report applied yet.
    pub fn new() -> Self {
        NodeState::default()
    }

    /// Whether a full report has been applied.
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// The state the node published last.
    pub fn state_seq(&self) -> u64 {
        self.state_seq
    }

    /// The node's beat at its last report.
    pub fn beat_seq(&self) -> u64 {
        self.beat_seq
    }

    /// The totals section.
    pub fn totals(&self) -> Option<&Totals> {
        self.totals.as_ref()
    }

    /// The host section.
    pub fn host(&self) -> Option<&Host> {
        self.host.as_ref()
    }

    /// The counts section.
    pub fn counts(&self) -> Option<&Counts> {
        self.counts.as_ref()
    }

    /// The holdings section.
    pub fn holdings(&self) -> Option<&Holdings> {
        self.holdings.as_ref()
    }

    /// The memory images section.
    pub fn images(&self) -> Option<&Arc<BTreeMap<ArtifactId, bool>>> {
        self.images.as_ref()
    }

    /// The disk section.
    pub fn disk(&self) -> Option<&Disk> {
        self.disk.as_ref()
    }

    /// What it serves to its peers, while it states it.
    pub fn range_provider(&self) -> Option<&Arc<RangeProvider>> {
        self.range_provider.as_ref()
    }

    /// Live mounts held per provider, in the inventory's order.
    pub fn mounts(&self) -> Option<&[u32]> {
        self.mounts.as_deref()
    }

    /// What each tenant holds.
    pub fn tenants(&self) -> impl Iterator<Item = (&TenantId, Held<'_>)> {
        self.tenants
            .iter()
            .map(|(tenant, row)| (tenant, Held::new(&self.columns, row)))
    }

    /// How many tenants hold anything.
    pub fn tenant_count(&self) -> usize {
        self.tenants.len()
    }

    /// What one tenant holds.
    pub fn tenant(&self, tenant: &TenantId) -> Option<Held<'_>> {
        self.tenants
            .get(tenant)
            .map(|row| Held::new(&self.columns, row))
    }

    /// The tenants whose holdings differ between `before` and `after`, with what each held and
    /// holds. Of two states of one node it costs what moved between them.
    pub fn moved_tenants<'a>(
        before: &'a NodeState,
        after: &'a NodeState,
    ) -> impl Iterator<Item = (&'a TenantId, Option<Held<'a>>, Option<Held<'a>>)> {
        SharedMap::changes(&before.tenants, &after.tenants)
            .into_iter()
            .map(move |change| {
                let held = |of: &'a NodeState, row: Option<&'a Row>| {
                    row.map(|row| Held::new(&of.columns, row))
                };
                (
                    change.key,
                    held(before, change.before),
                    held(after, change.after),
                )
            })
    }

    /// Warm stock by tenant and key.
    pub fn warm(&self) -> &SharedMap<StockKey, WarmStock> {
        &self.warm
    }

    /// The digest of the tenant map.
    pub fn tenants_digest(&self) -> u64 {
        self.tenants_digest
    }

    /// The digest of the warm stock map.
    pub fn warm_digest(&self) -> u64 {
        self.warm_digest
    }

    /// Applies a report against the node's catalog and the stream's dictionaries.
    pub fn apply(
        &mut self,
        report: &facts::StateReport,
        catalog: &Catalog,
        dictionaries: &mut Dictionaries,
    ) -> Result<ReportOutcome> {
        let full = report.base_seq == 0;
        if full && report.warm_keys_reset {
            dictionaries.warm_keys.clear();
        }
        if !full && report.warm_keys_reset {
            return malformed("state report", "a warm key reset in a change report");
        }
        if !full && report.tenants_reset {
            return malformed("state report", "a tenant reset in a change report");
        }
        if report.tenants_reset {
            dictionaries.tenants.clear();
        }
        if full {
            dictionaries.tenants.expect(report.tenant_dict.len());
            dictionaries.warm_keys.expect(report.warm_keys.len());
        }
        for entry in &report.tenant_dict {
            let tenant = TenantId::parse(&entry.tenant_id)
                .or_else(|_| malformed("tenant dictionary", "a tenant ID that does not parse"))?;
            dictionaries.tenants.bind(entry.ordinal, tenant)?;
        }
        for entry in &report.warm_keys {
            let key = WarmKeyText::parse(&entry.key).context(SchedulingSnafu)?;
            let key =
                WarmKeyText::parse_shared(TEXTS.share(key.as_str())).context(SchedulingSnafu)?;
            dictionaries.warm_keys.bind(entry.ordinal, key)?;
        }
        if !full {
            if !self.initialized {
                return Ok(ReportOutcome::Gap(Gap::Base(
                    "a change report before any full report",
                )));
            }
            if report.base_seq != self.state_seq {
                return Ok(ReportOutcome::Gap(Gap::Base(
                    "the base is not the state held",
                )));
            }
            if self.columns != *catalog.columns() {
                return Ok(ReportOutcome::Gap(Gap::Base(
                    "the state held is of another catalog",
                )));
            }
        }
        let empty;
        let base: &NodeState = if full {
            empty = NodeState {
                columns: Arc::clone(catalog.columns()),
                ..NodeState::default()
            };
            &empty
        } else {
            self
        };
        // Stage every keyed section first: a gap applies nothing.
        let tenants = match &report.tenants {
            Some(section) => match base.stage_tenants(section, catalog, dictionaries)? {
                Ok(staged) => Some(staged),
                Err(gap) => return Ok(ReportOutcome::Gap(gap)),
            },
            None => None,
        };
        let holdings = match &report.holdings {
            Some(section) => match base.stage_holdings(section)? {
                Ok(staged) => Some(staged),
                Err(gap) => return Ok(ReportOutcome::Gap(gap)),
            },
            None => None,
        };
        let warm = match &report.warm {
            Some(section) => match base.stage_warm(section, dictionaries)? {
                Ok(staged) => Some(staged),
                Err(gap) => return Ok(ReportOutcome::Gap(gap)),
            },
            None => None,
        };
        let new_totals = report
            .totals
            .as_ref()
            .map(|section| totals(section, catalog))
            .transpose()?;
        let new_host = report.host.as_ref().map(host).transpose()?;
        let new_images = report.images.as_ref().map(images).transpose()?;

        // Every check passed: apply.
        let mut changes = Changes {
            full,
            ..Changes::default()
        };
        if full {
            self.columns = Arc::clone(catalog.columns());
            self.tenants = SharedMap::new();
            self.tenants_digest = 0;
            self.held = Some(Row::default());
            self.warm = SharedMap::new();
            self.warm_digest = 0;
            self.totals = None;
            self.host = None;
            self.counts = None;
            self.holdings = None;
            self.images = None;
            self.disk = None;
            self.range_provider = None;
            self.mounts = None;
            changes.sections = true;
        }
        if let Some((staged, digest)) = tenants {
            if self.held.is_none() && self.tenants.is_empty() {
                self.held = Some(Row::default());
            }
            for tenant in staged.removed {
                if let Some(old) = self.tenants.remove(&tenant) {
                    self.moves(&old, &Row::default());
                }
            }
            if self.tenants.is_empty() {
                // All at once: a map filled entry by entry is copied and split on its way.
                self.held = sum_of(
                    self.columns.len(),
                    staged.upserts.iter().map(|(_, row)| row),
                );
                self.tenants = staged.upserts.into_iter().collect();
            } else {
                for (tenant, row) in staged.upserts {
                    let old = self.tenants.insert(tenant, row.clone()).unwrap_or_default();
                    self.moves(&old, &row);
                }
            }
            self.tenants_digest = digest;
        }
        if let Some((staged, revision, digest)) = holdings {
            let section = self.holdings.get_or_insert_with(Holdings::default);
            for template in staged.removed {
                section.templates.remove(&template);
            }
            if section.templates.is_empty() {
                section.templates = staged.upserts.into_iter().collect();
            } else {
                for (template, holding) in staged.upserts {
                    section.templates.insert(template, holding);
                }
            }
            section.revision = revision;
            section.digest = digest;
            section.cut = report.holdings.as_ref().is_some_and(|stated| stated.cut);
            changes.sections = true;
        }
        if let Some((staged, digest)) = warm {
            for key in staged.removed {
                self.warm.remove(&key);
            }
            if self.warm.is_empty() {
                self.warm = staged.upserts.into_iter().collect();
            } else {
                for (key, stock) in staged.upserts {
                    self.warm.insert(key, stock);
                }
            }
            self.warm_digest = digest;
            changes.sections = true;
        }
        if let Some(section) = new_totals {
            self.totals = Some(section);
            changes.sections = true;
        }
        if let Some(section) = new_host {
            self.host = Some(section);
            changes.sections = true;
        }
        if let Some(section) = &report.counts {
            self.counts = Some(Counts {
                running: section.running,
                paused: section.paused,
                inflight: section.inflight,
            });
            changes.sections = true;
        }
        if let Some(section) = new_images {
            self.images = Some(Arc::new(section));
            changes.sections = true;
        }
        if let Some(section) = &report.disk {
            self.disk = Some(Disk {
                free_sandbox_bytes: section.free_sandbox_bytes,
                free_artifact_bytes: section.free_artifact_bytes,
            });
            changes.sections = true;
        }
        if let Some(section) = &report.range_provider {
            let stated = section.inventory.as_ref().map(RangeProvider::decode);
            self.range_provider = stated.transpose()?.map(Arc::new);
            changes.sections = true;
        }
        if let Some(section) = &report.mounts {
            self.mounts = Some(section.counts.as_slice().into());
            changes.sections = true;
        }
        self.initialized = true;
        self.state_seq = report.state_seq;
        self.beat_seq = report.beat_seq;
        Ok(ReportOutcome::Applied(changes))
    }

    /// Counts one tenant's holdings anew in what all of them hold.
    fn moves(&mut self, before: &Row, after: &Row) {
        let Some(held) = &self.held else {
            return;
        };
        let sum = (0..self.columns.len())
            .map(|column| {
                held.get(column)
                    .saturating_sub(before.get(column))
                    .checked_add(after.get(column))
            })
            .collect::<Option<Vec<u64>>>();
        self.held = sum.map(|sum| Row::of(&sum));
    }

    /// Drops the state: the next report must be full.
    pub fn reset(&mut self) {
        *self = NodeState::default();
    }

    /// Checks what a scheduler checks of a report: committed plus offered fits `allocatable`,
    /// and the tenants hold what the totals commit. Answers the first failed check.
    pub fn check(&self, allocatable: &ResourceVector) -> Option<&'static str> {
        let totals = self.totals.as_ref()?;
        let promised = totals.committed.checked_add(&totals.offered).ok()?;
        if !promised.fits_in(allocatable) {
            return Some("committed plus offered exceeds allocatable");
        }
        if !self.tenants.is_empty() || !totals.committed.is_zero() {
            let nothing = Row::default();
            let held = if self.tenants.is_empty() {
                &nothing
            } else {
                self.held.as_ref()?
            };
            if Held::new(&self.columns, held) != totals.committed {
                return Some("the tenants do not hold what the totals commit");
            }
        }
        None
    }
}

/// What the rows hold together; none where a sum does not fit.
fn sum_of<'a>(columns: usize, rows: impl Iterator<Item = &'a Row>) -> Option<Row> {
    let mut sum = vec![0u64; columns];
    for row in rows {
        for (column, sum) in sum.iter_mut().enumerate() {
            *sum = sum.checked_add(row.get(column))?;
        }
    }
    Some(Row::of(&sum))
}

type GapOr<T> = std::result::Result<T, Gap>;

trait Stage {
    fn columns(&self) -> &[ResourceName];
    fn tenants_held(&self) -> &SharedMap<TenantId, Row>;
    fn tenants_digest(&self) -> u64;
    fn holdings(&self) -> Option<&Holdings>;
    fn warm_held(&self) -> &SharedMap<StockKey, WarmStock>;
    fn warm_digest(&self) -> u64;

    #[allow(clippy::type_complexity)]
    fn stage_tenants(
        &self,
        section: &facts::TenantSection,
        catalog: &Catalog,
        dictionaries: &Dictionaries,
    ) -> Result<GapOr<(Staged<TenantId, Row>, u64)>> {
        let mut digest = self.tenants_digest();
        let mut touched = BTreeSet::new();
        let mut removed = Vec::with_capacity(section.removed.len());
        for ordinal in &section.removed {
            let tenant = *dictionaries.tenants.get(*ordinal)?;
            if !touched.insert(tenant) {
                return malformed("tenant section", "a tenant named twice");
            }
            let Some(old) = self.tenants_held().get(&tenant) else {
                return Ok(Err(Gap::Entry("a removal of a tenant not held")));
            };
            digest = digest.wrapping_sub(tenant_hash(&tenant, Held::new(self.columns(), old)));
            removed.push(tenant);
        }
        let mut upserts = Vec::with_capacity(section.upserts.len());
        for upsert in &section.upserts {
            let tenant = *dictionaries.tenants.get(upsert.tenant_ordinal)?;
            if !touched.insert(tenant) {
                return malformed("tenant section", "a tenant named twice");
            }
            let row = catalog.row(upsert.held.as_ref())?;
            if let Some(old) = self.tenants_held().get(&tenant) {
                digest = digest.wrapping_sub(tenant_hash(&tenant, Held::new(self.columns(), old)));
            }
            digest = digest.wrapping_add(tenant_hash(&tenant, Held::new(catalog.columns(), &row)));
            upserts.push((tenant, row));
        }
        if digest != section.digest {
            return Ok(Err(Gap::Digest("the tenant digest differs")));
        }
        Ok(Ok((Staged { upserts, removed }, digest)))
    }

    #[allow(clippy::type_complexity)]
    fn stage_holdings(
        &self,
        section: &facts::HoldingsSection,
    ) -> Result<GapOr<(Staged<Arc<str>, Holding>, u64, u64)>> {
        limits::names(
            "holdings",
            section
                .upserts
                .iter()
                .map(|upsert| upsert.template.as_str()),
            limits::TEMPLATES,
        )?;
        let empty = SharedMap::new();
        let (held, mut digest) = self.holdings().map_or((&empty, 0), |holdings| {
            (&holdings.templates, holdings.digest)
        });
        let mut touched = BTreeSet::new();
        let mut removed = Vec::with_capacity(section.removed.len());
        for template in &section.removed {
            let Some(old) = held.get(template.as_str()) else {
                return Ok(Err(Gap::Entry("a removal of a holding not held")));
            };
            if !touched.insert(template.as_str()) {
                return Ok(Err(Gap::Entry("a holding named twice")));
            }
            digest = digest.wrapping_sub(old.hash);
            removed.push(TEXTS.share(template.as_str()));
        }
        let mut upserts = Vec::with_capacity(section.upserts.len());
        for upsert in &section.upserts {
            if !touched.insert(upsert.template.as_str()) {
                return Ok(Err(Gap::Entry("a holding named twice")));
            }
            let new = holding(upsert);
            if let Some(old) = held.get(upsert.template.as_str()) {
                digest = digest.wrapping_sub(old.hash);
            }
            digest = digest.wrapping_add(new.hash);
            upserts.push((TEXTS.share(upsert.template.as_str()), new));
        }
        if digest != section.digest {
            return Ok(Err(Gap::Digest("the holdings digest differs")));
        }
        let fresh = upserts
            .iter()
            .filter(|(template, _)| !held.contains_key(template))
            .count();
        limits::within(
            "holdings",
            (held.len() + fresh).saturating_sub(removed.len()),
            limits::TEMPLATES,
        )?;
        Ok(Ok((Staged { upserts, removed }, section.revision, digest)))
    }

    #[allow(clippy::type_complexity)]
    fn stage_warm(
        &self,
        section: &facts::WarmSection,
        dictionaries: &Dictionaries,
    ) -> Result<GapOr<(Staged<StockKey, WarmStock>, u64)>> {
        let mut digest = self.warm_digest();
        let mut touched = BTreeSet::new();
        let mut removed = Vec::with_capacity(section.removed.len());
        for reference in &section.removed {
            let key = (
                *dictionaries.tenants.get(reference.tenant_ordinal)?,
                dictionaries.warm_keys.get(reference.key_ordinal)?.clone(),
            );
            if !touched.insert(key.clone()) {
                return malformed("warm section", "an entry named twice");
            }
            let Some(old) = self.warm_held().get(&key) else {
                return Ok(Err(Gap::Entry("a removal of warm stock not held")));
            };
            digest = digest.wrapping_sub(warm_hash(&key, old));
            removed.push(key);
        }
        let mut upserts = Vec::with_capacity(section.upserts.len());
        for upsert in &section.upserts {
            let key = (
                *dictionaries.tenants.get(upsert.tenant_ordinal)?,
                dictionaries.warm_keys.get(upsert.key_ordinal)?.clone(),
            );
            if !touched.insert(key.clone()) {
                return malformed("warm section", "an entry named twice");
            }
            let stock = WarmStock {
                ready: upsert.ready,
                creating: upsert.creating,
                oldest_ready_age_secs: upsert.oldest_ready_age_secs,
            };
            if let Some(old) = self.warm_held().get(&key) {
                digest = digest.wrapping_sub(warm_hash(&key, old));
            }
            digest = digest.wrapping_add(warm_hash(&key, &stock));
            upserts.push((key, stock));
        }
        if digest != section.digest {
            return Ok(Err(Gap::Digest("the warm stock digest differs")));
        }
        Ok(Ok((Staged { upserts, removed }, digest)))
    }
}

impl Stage for NodeState {
    fn columns(&self) -> &[ResourceName] {
        &self.columns
    }
    fn tenants_held(&self) -> &SharedMap<TenantId, Row> {
        &self.tenants
    }
    fn tenants_digest(&self) -> u64 {
        self.tenants_digest
    }
    fn holdings(&self) -> Option<&Holdings> {
        self.holdings.as_ref()
    }
    fn warm_held(&self) -> &SharedMap<StockKey, WarmStock> {
        &self.warm
    }
    fn warm_digest(&self) -> u64 {
        self.warm_digest
    }
}

#[cfg(test)]
#[path = "state.test.rs"]
mod tests;
