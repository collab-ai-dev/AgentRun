//! The native network's families as the control process reports them.

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet};

use crate::conntrack::TableFill;
use crate::ipam::IpamCounts;
use crate::stock::SlotStock;

/// An address family of the IPAM's subnets.
#[derive(Clone, Copy, Debug, LabelSet)]
#[label(name = "family")]
pub enum IpamFamily {
    /// IPv4.
    Ipv4,
    /// IPv6.
    Ipv6,
}

/// A state of the IPAM's subnets.
#[derive(Clone, Copy, Debug, LabelSet)]
#[label(name = "state")]
pub enum IpamState {
    /// Held by a live, stocked or pooled slot.
    Live,
    /// Retired, waiting for the sweep.
    Sweeping,
    /// Swept, waiting for the reuse delay.
    Cooling,
    /// Free.
    Free,
}

/// The labels of the IPAM's subnets.
#[derive(Clone, Copy, Debug, LabelSet)]
pub struct IpamSlot {
    /// The family.
    pub family: IpamFamily,
    /// The state.
    pub state: IpamState,
}

/// How the serving end answered an admission.
#[derive(Clone, Copy, Debug, LabelSet)]
#[label(name = "outcome")]
pub enum AdmissionOutcome {
    /// Served.
    Admitted,
    /// Refused.
    Refused,
    /// Gone.
    Retired,
}

/// How an egress worker group stands.
#[derive(Clone, Copy, Debug, LabelSet)]
#[label(name = "state")]
pub enum GroupState {
    /// Of the active version, its worker heard.
    Ready,
    /// Its worker not heard: it takes no new execution.
    Silent,
    /// Of a version that has not taken over yet.
    Preparing,
    /// Of an older version, serving on.
    Draining,
    /// Its process still to be stopped.
    Stopping,
}

/// How a place of an egress worker group stands.
#[derive(Clone, Copy, Debug, LabelSet)]
#[label(name = "state")]
pub enum PlaceState {
    /// Held by an execution.
    Used,
    /// Free, in a ready group.
    Free,
}

/// How the egress workers stand, for [`NetMetrics::workers`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkerCounts {
    /// Groups of the active version whose worker is heard.
    pub ready: u64,
    /// Groups whose worker is not heard.
    pub silent: u64,
    /// Groups of a version that has not taken over yet.
    pub preparing: u64,
    /// Groups of an older version that serve on.
    pub draining: u64,
    /// Groups whose process is still to be stopped.
    pub stopping: u64,
    /// Places executions hold.
    pub used: u64,
    /// Free places of the ready groups.
    pub free: u64,
    /// Whether a new version waits because every process serves executions.
    pub version_blocked: bool,
    /// Admissions no worker serves: refused, or with no place, and offered again.
    pub unserved: u64,
}

/// A connection tracking table of the host.
#[derive(Clone, Copy, Debug, LabelSet)]
#[label(name = "table")]
pub enum ConnectionTable {
    /// The hub's: every guest's flows.
    Hub,
    /// The root namespace's: those the egress workers carry on.
    Root,
}

/// What a guest's refused flow would have been.
#[derive(Clone, Copy, Debug, LabelSet)]
#[label(name = "protocol")]
pub enum RefusedFlow {
    /// A TCP connection.
    Tcp,
    /// A flow of any other protocol.
    Datagrams,
}

/// The native network's families.
#[derive(Debug, Collection)]
#[metrics(prefix = "agentrun_")]
pub struct NetMetrics {
    /// Admissions recorded open.
    native_admissions: Gauge,
    /// Admissions retired and not yet answered as gone.
    native_admissions_retiring: Gauge,
    /// How long the oldest retirement no worker confirmed waits, in seconds.
    native_admission_retiring_seconds: Gauge,
    /// Admissions no egress worker serves: refused, or with no place, and offered again.
    native_admissions_unserved: Gauge,
    /// Egress worker groups by state.
    native_worker_groups: Gauge<GroupState, { GroupState::CARDINALITY }>,
    /// Places for executions in the egress worker groups, by state.
    native_worker_places: Gauge<PlaceState, { PlaceState::CARDINALITY }>,
    /// 1 while a new egress worker version waits because every process serves executions.
    native_worker_version_blocked: Gauge,
    /// Admission marks never handed out in this epoch.
    native_marks_remaining: Gauge,
    /// Running sandboxes that go on without a network, which the node tries to open again.
    native_runs_without_network: Gauge,
    /// Networks closed under their sandboxes, whose policy or tenant was revoked.
    native_networks_revoked_total: Counter,
    /// Sandboxes whose network waits to be closed for that.
    native_revocations_waiting: Gauge,
    /// The transit pools' subnets by family and state.
    native_network_ipam_slots: Gauge<IpamSlot, { IpamSlot::CARDINALITY }>,
    /// The serving end's answers to admissions.
    native_admission_answers_total: Counter<AdmissionOutcome, { AdmissionOutcome::CARDINALITY }>,
    /// Ready slots of the slot stock.
    native_slot_stock_ready: Gauge,
    /// The slot stock's target.
    native_slot_stock_target: Gauge,
    /// Slots waiting to be destroyed.
    native_slot_stock_doomed: Gauge,
    /// Retired generations waiting for the sweep.
    native_sweep_waiting: Gauge,
    /// Slots of ended runs that wait for a thread that releases them.
    native_slot_releases_waiting: Gauge,
    /// Generations, zones and subnets with an object in the kernel that no sweep deleted.
    native_sweep_apart: Gauge,
    /// Entries of the connection tracking tables.
    native_conntrack_entries: Gauge<ConnectionTable, { ConnectionTable::CARDINALITY }>,
    /// The most entries each table holds; 0 where nothing bounds it.
    native_conntrack_maximum: Gauge,
    /// Packets that would have opened a flow past their guest's rate.
    native_flows_refused_total: Counter<RefusedFlow, { RefusedFlow::CARDINALITY }>,
    /// Packets of egress workers to destinations the node denies, dropped by the kernel behind the
    /// worker's own verdict.
    native_denied_dials_total: Counter,
    /// Entries deleted from the hub's table because it filled.
    native_conntrack_trimmed_total: Counter,
    /// Changes of the nf_tables rules that did not take: a refused one waits for the kernel under
    /// the lock every other change of the namespace needs.
    native_refused_transactions_total: Counter<ConnectionTable, { ConnectionTable::CARDINALITY }>,
}

/// The process's native network families.
pub static NET_METRICS: NetMetrics = NetMetrics::new();

fn gauge(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

impl NetMetrics {
    /// Records the admissions open and retiring.
    pub fn admissions(&self, open: u64, retiring: u64) {
        self.native_admissions.set(gauge(open));
        self.native_admissions_retiring.set(gauge(retiring));
    }

    /// Records the marks left in the epoch.
    pub fn marks_remaining(&self, remaining: u64) {
        self.native_marks_remaining.set(gauge(remaining));
    }

    /// Records the running sandboxes that go on without a network.
    pub fn runs_without_network(&self, runs: usize) {
        self.native_runs_without_network.set(gauge(runs as u64));
    }

    /// Counts one network closed for a revocation.
    pub fn network_revoked(&self) {
        self.native_networks_revoked_total.inc();
    }

    /// Records the sandboxes whose network waits to be closed for a revocation.
    pub fn revocations_waiting(&self, waiting: usize) {
        self.native_revocations_waiting.set(gauge(waiting as u64));
    }

    /// Counts one ended run whose slot is to be released, or that one has been.
    pub fn slot_release(&self, waits: bool) {
        if waits {
            self.native_slot_releases_waiting.inc();
        } else {
            self.native_slot_releases_waiting.dec();
        }
    }

    /// Records the IPAM's counts; both families track the same subnets.
    pub fn ipam(&self, counts: IpamCounts, families: (bool, bool)) {
        for (family, carried) in [
            (IpamFamily::Ipv4, families.0),
            (IpamFamily::Ipv6, families.1),
        ] {
            for (state, value) in [
                (IpamState::Live, counts.live),
                (IpamState::Sweeping, counts.sweeping),
                (IpamState::Cooling, counts.cooling),
                (IpamState::Free, counts.free),
            ] {
                let value = if carried { gauge(value) } else { 0 };
                self.native_network_ipam_slots
                    .with(IpamSlot { family, state })
                    .set(value);
            }
        }
        self.native_sweep_waiting.set(gauge(counts.sweeping));
        self.native_sweep_apart.set(gauge(counts.apart));
    }

    /// Records how full the connection tracking tables are.
    pub fn connections(&self, fill: &TableFill, root_entries: Option<u64>) {
        self.native_conntrack_entries
            .with(ConnectionTable::Hub)
            .set(gauge(fill.entries));
        if let Some(entries) = root_entries {
            self.native_conntrack_entries
                .with(ConnectionTable::Root)
                .set(gauge(entries));
        }
        self.native_conntrack_maximum.set(gauge(fill.maximum));
    }

    /// Counts the flows refused since the last look.
    pub fn refused_flows(&self, tcp: u64, datagrams: u64) {
        self.native_flows_refused_total
            .with(RefusedFlow::Tcp)
            .add(tcp);
        self.native_flows_refused_total
            .with(RefusedFlow::Datagrams)
            .add(datagrams);
    }

    /// Counts the egress workers' packets to denied destinations that the kernel dropped since the
    /// last look.
    pub fn denied_dials(&self, packets: u64) {
        self.native_denied_dials_total.add(packets);
    }

    /// Counts the entries a trim deleted.
    pub fn trimmed(&self, entries: u64) {
        self.native_conntrack_trimmed_total.add(entries);
    }

    /// Counts one change of the rules of a namespace that did not take.
    pub fn refused_transaction(&self, table: ConnectionTable) {
        self.native_refused_transactions_total.with(table).inc();
    }

    /// Counts an answer of the serving end.
    pub fn answer(&self, outcome: AdmissionOutcome) {
        self.native_admission_answers_total.with(outcome).inc();
    }

    /// Records how long the oldest retirement no worker confirmed waits; none waits: 0.
    pub fn oldest_retirement(&self, waits: Option<std::time::Duration>) {
        self.native_admission_retiring_seconds
            .set(gauge(waits.map_or(0, |waits| waits.as_secs())));
    }

    /// Records how the egress workers stand.
    pub fn workers(&self, counts: &WorkerCounts) {
        let groups = &self.native_worker_groups;
        groups.with(GroupState::Ready).set(gauge(counts.ready));
        groups.with(GroupState::Silent).set(gauge(counts.silent));
        groups
            .with(GroupState::Preparing)
            .set(gauge(counts.preparing));
        groups
            .with(GroupState::Draining)
            .set(gauge(counts.draining));
        groups
            .with(GroupState::Stopping)
            .set(gauge(counts.stopping));
        let places = &self.native_worker_places;
        places.with(PlaceState::Used).set(gauge(counts.used));
        places.with(PlaceState::Free).set(gauge(counts.free));
        self.native_worker_version_blocked
            .set(i64::from(counts.version_blocked));
        self.native_admissions_unserved.set(gauge(counts.unserved));
    }

    /// Records the slot stock.
    pub fn stock<T>(&self, stock: &SlotStock<T>) {
        self.native_slot_stock_ready
            .set(gauge(stock.ready() as u64));
        self.native_slot_stock_target
            .set(gauge(stock.target() as u64));
        self.native_slot_stock_doomed
            .set(gauge(stock.doomed() as u64));
    }
}

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
