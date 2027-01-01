//! The native network's families as the control process reports them.

use std::time::Duration;

use agentrun_metrics::{Collection, Counter, Gauge, Histogram, LabelSet};

use crate::conntrack::TableFill;
use crate::ipam::IpamCounts;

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
    /// A TCP connection past the direct ones the guest holds open.
    Direct,
}

/// Why a slot is destroyed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "reason")]
pub enum Doom {
    /// The stock had no use of it for a long quiet time.
    Surplus,
    /// It was released, and its VMM's exit or its admission's end was not told in time.
    Late,
    /// Too many released slots waited for either.
    TooMany,
    /// It came back to a full stock.
    NoRoom,
    /// Its queue was not lent.
    NotLent,
    /// Its queue was not attached again after a restart.
    NotAttached,
    /// Its recycle failed, or there was no generation for it.
    NotRecycled,
    /// Its build failed after its link was made.
    NotBuilt,
    /// It was built by other settings.
    OtherBuild,
}

/// How a start came to its slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "outcome")]
pub enum Supplied {
    /// A ready one at once.
    Ready,
    /// One that was stocked while it waited.
    Waited,
    /// One it built itself.
    Built,
    /// None by its deadline.
    Refused,
}

/// A step of a slot's life that works on the kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "step")]
pub enum SlotStep {
    /// A refill's build.
    Build,
    /// A start's own build.
    OwnBuild,
    /// The attach of an earlier process's slot.
    Attach,
    /// A recycle.
    Recycle,
    /// A destruction.
    Destroy,
    /// The removal of a link no slot accounts for.
    Remove,
}

/// How a step of a slot's life ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "outcome")]
pub enum StepEnd {
    /// Done.
    Done,
    /// Not begun: the pools had no generation to give, and one comes back.
    Waits,
    /// It failed.
    Failed,
    /// It panicked.
    Panicked,
}

/// The labels of the steps.
#[derive(Clone, Copy, Debug, LabelSet)]
pub struct EndedStep {
    /// The step.
    pub step: SlotStep,
    /// Its end.
    pub outcome: StepEnd,
}

/// Where a slot is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "place")]
pub enum SlotPlace {
    /// Ready in the stock.
    Ready,
    /// An earlier process's, its queue to be attached.
    Attaching,
    /// With a pooled VMM process.
    Pooled,
    /// A run's.
    Held,
    /// Released, and not yet recycled.
    Released,
    /// Waiting to be destroyed.
    Doomed,
    /// A link no slot accounts for, waiting to be removed.
    Stray,
}

/// How many slots are in each place, for [`NetMetrics::stock`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotCounts {
    /// Ready in the stock.
    pub ready: usize,
    /// Earlier processes', their queues to be attached.
    pub attaching: usize,
    /// With pooled VMM processes.
    pub pooled: usize,
    /// Runs'.
    pub held: usize,
    /// Released, and not yet recycled.
    pub released: usize,
    /// Waiting to be destroyed.
    pub doomed: usize,
    /// Links no slot accounts for.
    pub strays: usize,
    /// The ready slots the refill builds up to.
    pub target: usize,
    /// Starts that wait for a slot.
    pub waiting: usize,
}

/// A netfilter socket whose waiting transactions join.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "socket")]
pub enum TableSocket {
    /// The hub's for what slots are made, recycled and swept with.
    HubSlots,
    /// The hub's for what a start and an end wait for: bindings and gates.
    HubGates,
    /// The root namespace's.
    Root,
}

impl TableSocket {
    /// Its ruleset, for errors.
    pub const fn what(self) -> &'static str {
        match self {
            TableSocket::HubSlots | TableSocket::HubGates => "the hub's tables",
            TableSocket::Root => "the root namespace's tables",
        }
    }
}

/// How a transaction ended for its caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "outcome")]
pub enum TransactionEnd {
    /// Applied.
    Applied,
    /// Refused: nothing of it applied.
    Refused,
    /// The kernel did not say, or the socket failed.
    Unknown,
}

/// The labels of the transactions.
#[derive(Clone, Copy, Debug, LabelSet)]
pub struct EndedTransaction {
    /// Its socket.
    pub socket: TableSocket,
    /// Its end.
    pub outcome: TransactionEnd,
}

/// 12 edges from 20 µs to the 2 s a batch waits for its answers, and past it.
pub const TRANSACTION_EDGES: [f64; 12] = [
    0.000_02, 0.000_05, 0.000_1, 0.000_25, 0.001, 0.002_5, 0.005, 0.015, 0.05, 0.25, 1.0, 2.5,
];

/// 11 edges from the 100 µs of a request nothing holds up to a kernel that is not coming back.
pub const STEP_EDGES: [f64; 11] = [
    0.000_1, 0.000_25, 0.000_5, 0.001, 0.002_5, 0.005, 0.015, 0.05, 0.25, 1.0, 5.0,
];

/// 8 edges from a transaction alone.
pub const BATCH_EDGES: [f64; 8] = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 256.0];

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
    /// The node's slots, by where they are.
    native_slots: Gauge<SlotPlace, { SlotPlace::CARDINALITY }>,
    /// The slot stock's target.
    native_slot_stock_target: Gauge,
    /// Starts that wait for a slot.
    native_slot_waits: Gauge,
    /// Starts, by how they came to their slot.
    native_slots_supplied_total: Counter<Supplied, { Supplied::CARDINALITY }>,
    /// Slots queued for destruction, by why.
    native_slots_doomed_total: Counter<Doom, { Doom::CARDINALITY }>,
    /// Steps on slots, by their end.
    native_slot_steps_total: Counter<EndedStep, { EndedStep::CARDINALITY }>,
    /// How long a step on a slot took. A build asks the kernel for a link, whose lock is one for
    /// the whole host: what else holds it shows here.
    #[metric(buckets = STEP_EDGES)]
    native_slot_step_seconds: Histogram<11, SlotStep, { SlotStep::CARDINALITY }>,
    /// Addresses given out before the pools' reuse delay was over, since there was no other.
    native_early_reuse_total: Counter,
    /// Retired generations waiting for the sweep.
    native_sweep_waiting: Gauge,
    /// How long the oldest of them waits, in seconds.
    native_sweep_waiting_seconds: Gauge,
    /// How long a sweep pass took.
    #[metric(buckets = STEP_EDGES)]
    native_sweep_seconds: Histogram<11>,
    /// 1 while the root end of the node's uplink has a carrier.
    native_uplink_up: Gauge,
    /// Generations, zones and subnets with an object in the kernel that no sweep deleted.
    native_sweep_apart: Gauge,
    /// Entries of the connection tracking tables.
    native_conntrack_entries: Gauge<ConnectionTable, { ConnectionTable::CARDINALITY }>,
    /// The most entries each table holds; 0 where nothing bounds it.
    native_conntrack_maximum: Gauge,
    /// Packets that would have opened a flow past their guest's rate, or past the direct flows it
    /// may hold open.
    native_flows_refused_total: Counter<RefusedFlow, { RefusedFlow::CARDINALITY }>,
    /// Packets of egress workers to destinations the node denies, dropped by the kernel behind the
    /// worker's own verdict.
    native_denied_dials_total: Counter,
    /// Entries deleted from the hub's table because it filled.
    native_conntrack_trimmed_total: Counter,
    /// Changes of the nf_tables rules that did not take: a refused one waits for the kernel under
    /// the lock every other change of the namespace needs.
    native_refused_transactions_total: Counter<ConnectionTable, { ConnectionTable::CARDINALITY }>,
    /// Transactions of the network's tables, by their end.
    nft_transactions_total: Counter<EndedTransaction, { EndedTransaction::CARDINALITY }>,
    /// How long a transaction waited until its batch was sent.
    #[metric(buckets = TRANSACTION_EDGES)]
    nft_wait_seconds: Histogram<12, TableSocket, { TableSocket::CARDINALITY }>,
    /// How long a batch took, from its send to the last answer.
    #[metric(buckets = TRANSACTION_EDGES)]
    nft_send_seconds: Histogram<12, TableSocket, { TableSocket::CARDINALITY }>,
    /// The transactions of a batch.
    #[metric(buckets = BATCH_EDGES)]
    nft_batch_transactions: Histogram<8, TableSocket, { TableSocket::CARDINALITY }>,
    /// Callers that panicked while they sent for others.
    nft_leader_panics_total: Counter,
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

    /// Records how long the oldest retired generation waits for the sweep; none waits: 0.
    pub fn sweep_waits(&self, waits: Option<Duration>) {
        self.native_sweep_waiting_seconds
            .set(gauge(waits.map_or(0, |waits| waits.as_secs())));
    }

    /// Records one sweep pass.
    pub fn swept(&self, took: Duration) {
        self.native_sweep_seconds.observe_duration(took);
    }

    /// Records whether the uplink has a carrier.
    pub fn uplink(&self, up: bool) {
        self.native_uplink_up.set(i64::from(up));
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
    pub fn refused_flows(&self, flow: RefusedFlow, packets: u64) {
        self.native_flows_refused_total.with(flow).add(packets);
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

    /// Records how long one transaction waited for its send.
    pub fn transaction_waited(&self, socket: TableSocket, wait: Duration) {
        self.nft_wait_seconds.with(socket).observe_duration(wait);
    }

    /// Records one batch of `transactions` that took `took`.
    pub fn batch_sent(&self, socket: TableSocket, transactions: usize, took: Duration) {
        self.nft_send_seconds.with(socket).observe_duration(took);
        self.nft_batch_transactions
            .with(socket)
            .observe(transactions as u64);
    }

    /// Counts one transaction by its end.
    pub fn transaction_ended(&self, socket: TableSocket, outcome: TransactionEnd) {
        self.nft_transactions_total
            .with(EndedTransaction { socket, outcome })
            .inc();
    }

    /// Counts a caller that panicked while it sent for others.
    pub fn leader_panicked(&self) {
        self.nft_leader_panics_total.inc();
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

    /// Records where the slots are.
    pub fn slots(&self, counts: &SlotCounts) {
        for (place, slots) in [
            (SlotPlace::Ready, counts.ready),
            (SlotPlace::Attaching, counts.attaching),
            (SlotPlace::Pooled, counts.pooled),
            (SlotPlace::Held, counts.held),
            (SlotPlace::Released, counts.released),
            (SlotPlace::Doomed, counts.doomed),
            (SlotPlace::Stray, counts.strays),
        ] {
            self.native_slots.with(place).set(gauge(slots as u64));
        }
        self.native_slot_stock_target
            .set(gauge(counts.target as u64));
        self.native_slot_waits.set(gauge(counts.waiting as u64));
    }

    /// Counts one start by how it came to its slot.
    pub fn slot_supplied(&self, how: Supplied) {
        self.native_slots_supplied_total.with(how).inc();
    }

    /// The starts counted that came to their slot as `how`.
    pub fn supplied(&self, how: Supplied) -> u64 {
        self.native_slots_supplied_total.get(how)
    }

    /// Counts one slot queued for destruction.
    pub fn slot_doomed(&self, why: Doom) {
        self.native_slots_doomed_total.with(why).inc();
    }

    /// Records one step on a slot, which took `took`.
    pub fn slot_step(&self, step: SlotStep, outcome: StepEnd, took: Duration) {
        if outcome != StepEnd::Waits {
            self.native_slot_step_seconds
                .with(step)
                .observe_duration(took);
        }
        self.native_slot_steps_total
            .with(EndedStep { step, outcome })
            .inc();
    }

    /// Counts addresses given out before their delay was over.
    pub fn early_reuse(&self, addresses: u64) {
        self.native_early_reuse_total.add(addresses);
    }
}

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
