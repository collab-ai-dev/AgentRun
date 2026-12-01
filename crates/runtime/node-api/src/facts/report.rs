//! State reports: the node's state at one instant ([`StateSnapshot`]), its publication under a
//! rising `state_seq` ([`StatePublisher`]), and each stream's encoder of full and change reports
//! against what it sent last ([`StateEncoder`]), with the stream's tenant ordinals
//! ([`TenantOrdinals`]).
//!
//! The engine holds no warm stock, template holdings, memory images or live mounts yet: those
//! sections are stated empty in a full report and never change; disk and network are not
//! measured and are never sent.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use agentrun_fact_wire::TENANT_ORDINALS;
use agentrun_fact_wire::digest::tenant_entry_hash;
use agentrun_fact_wire::node::v1 as facts;
use agentrun_identity::TenantId;
use agentrun_launch::{Charge, PressureLevel};
use agentrun_node::{DrainProgress, Engine, FenceReason};
use agentrun_node_store::NodeState;
use agentrun_scheduling::standard_catalog;
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;
use snafu::ResultExt;

use crate::error::{LaunchSnafu, NodeApiError, Result};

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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
    /// Running sandboxes.
    pub running: u64,
    /// Paused sandboxes.
    pub paused: u64,
    /// Sandboxes in a transition.
    pub inflight: u32,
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
            running,
            paused,
            inflight,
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

/// One stream's encoder of state reports.
#[derive(Debug)]
pub(crate) struct StateEncoder {
    sections: BTreeSet<i32>,
    catalog: Arc<CatalogIndex>,
    last: Option<Sent>,
}

impl StateEncoder {
    /// An encoder of the sections a reader subscribed to.
    pub(crate) fn new(sections: impl IntoIterator<Item = i32>, catalog: Arc<CatalogIndex>) -> Self {
        StateEncoder {
            sections: sections.into_iter().collect(),
            catalog,
            last: None,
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
            && !(unchanged(&|old| old.committed == snapshot.committed)
                && base
                    .as_ref()
                    .is_some_and(|sent| sent.capacity_revision == published.capacity_revision))
        {
            report.totals = Some(facts::StateTotals {
                capacity_revision: published.capacity_revision,
                queue_revision: 1,
                committed: Some(wire_occupancy(&snapshot.committed)),
                offered: Some(facts::OccupancyVector::default()),
                queued_tickets: 0,
                live_offers: 0,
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
            })
        {
            report.host = Some(facts::HostState {
                pressure: snapshot.pressure,
                host_memory: None,
                traffic_degraded: false,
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
        if base.is_none() {
            if self.reads(facts::StateSection::Holdings) {
                report.holdings = Some(facts::HoldingsSection::default());
            }
            if self.reads(facts::StateSection::Images) {
                report.images = Some(facts::MemoryImages::default());
            }
            if self.reads(facts::StateSection::Warm) {
                report.warm = Some(facts::WarmSection::default());
                report.warm_keys_reset = true;
            }
            if self.reads(facts::StateSection::RangeProvider) {
                report.range_provider = Some(facts::RangeProviderSection::default());
            }
            if self.reads(facts::StateSection::Mounts) {
                report.mounts = Some(facts::MountsSection::default());
            }
        }
        report.tenant_dict = ordinals.take_additions();
        self.last = Some(Sent {
            state_seq: report.state_seq,
            capacity_revision: published.capacity_revision,
            snapshot: Arc::clone(snapshot),
        });
        Ok(report)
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

#[cfg(test)]
#[path = "report.test.rs"]
mod tests;
