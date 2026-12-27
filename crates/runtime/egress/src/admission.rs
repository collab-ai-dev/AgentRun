//! The admissions a worker serves: one lifetime of one sandbox run's permission to use the
//! network, named by a mark within a network epoch. Each holds its listeners' addresses, its
//! forwards, its usage baseline, its flow budget and the token that cuts its flows.

use std::net::SocketAddr;
use std::sync::Arc;

use agentrun_node_channel::net::v1 as wire;
use tokio_util::sync::CancellationToken;

use crate::audit::DenialLog;
use crate::exports::{ExportService, READS_PER_EXECUTION};
use crate::judge::{Judge, socket_of};
use crate::live::LiveSockets;
use crate::metrics::METRICS;

/// Which admission: the epoch its mark was handed out in, and the mark.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AdmissionKey {
    /// The network epoch.
    pub epoch: String,
    /// The mark, unique within the epoch.
    pub mark: u32,
}

impl AdmissionKey {
    /// The key of a channel key.
    pub fn of(key: &wire::AdmissionKey) -> Self {
        AdmissionKey {
            epoch: key.network_epoch.clone(),
            mark: key.mark,
        }
    }

    /// The key as the channel spells it.
    pub fn to_wire(&self) -> wire::AdmissionKey {
        wire::AdmissionKey {
            network_epoch: self.epoch.clone(),
            mark: self.mark,
        }
    }
}

/// Which execution a group holds: (network epoch, sandbox ID, generation). An admission key or
/// a policy transfer does not move it to another group.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ExecutionKey {
    /// The network epoch.
    pub epoch: String,
    /// The sandbox.
    pub sandbox: String,
    /// The slot generation.
    pub generation: u64,
}

/// A TAP's counters, from the host's side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    pub rx_bytes: u64,
    pub rx_packets: u64,
    pub tx_bytes: u64,
    pub tx_packets: u64,
}

impl Counters {
    /// The counters of a channel message.
    pub fn of(counters: &wire::LinkCounters) -> Self {
        Counters {
            rx_bytes: counters.rx_bytes,
            rx_packets: counters.rx_packets,
            tx_bytes: counters.tx_bytes,
            tx_packets: counters.tx_packets,
        }
    }
}

/// An admission's usage baseline: the counters the control process read before it sent the
/// admission, and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Baseline {
    /// The counters.
    pub counters: Counters,
    /// When they were taken, Unix milliseconds.
    pub since_ms: i64,
}

impl Baseline {
    /// What crossed the guest's interface since the baseline: a counter below its baseline
    /// counts zero. The TAP's received bytes are what the guest sent.
    pub fn traffic(&self, now: &Counters) -> wire::GuestTraffic {
        let base = &self.counters;
        wire::GuestTraffic {
            to_guest_bytes: now.tx_bytes.saturating_sub(base.tx_bytes),
            to_guest_packets: now.tx_packets.saturating_sub(base.tx_packets),
            from_guest_bytes: now.rx_bytes.saturating_sub(base.rx_bytes),
            from_guest_packets: now.rx_packets.saturating_sub(base.rx_packets),
            since_ms: self.since_ms,
        }
    }
}

/// A connection a guest opens to a forward's gateway port goes to its server, past no policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Forward {
    /// Where the guest reaches it.
    pub guest: SocketAddr,
    /// The server on the node's loopback.
    pub host: SocketAddr,
}

/// The most forwards of an admission: one a live mount, from port 2049.
pub const MAX_FORWARDS: usize = 16;

/// Which bound refused a flow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlowRefusal {
    /// The sandbox holds as many flows as one may.
    SandboxFlows,
    /// The sandbox holds its part, and the places every sandbox may take are taken.
    WorkerFlows,
}

/// What of a worker's flow places nobody holds.
#[derive(Debug)]
struct Free {
    /// The places past the parts.
    common: u32,
    /// The parts no sandbox has.
    parts: u32,
}

/// The flow places of a worker. Half of them are split into one part for each sandbox the worker
/// may serve, which nobody else takes, there or not: what one sandbox holds never refuses another
/// its part. The other half goes to whoever asks first.
#[derive(Debug)]
pub struct WorkerBudget {
    part: u32,
    free: parking_lot::Mutex<Free>,
}

impl WorkerBudget {
    /// The places of a worker that carries `total` flows of at most `sandboxes` sandboxes.
    pub fn new(total: u32, sandboxes: u32) -> Arc<Self> {
        let part = total / 2 / sandboxes.max(1);
        Arc::new(WorkerBudget {
            part,
            free: parking_lot::Mutex::new(Free {
                common: total - part * sandboxes,
                parts: sandboxes,
            }),
        })
    }

    /// The budget of one sandbox, which holds at most `max` flows.
    pub fn sandbox(self: &Arc<Self>, max: u32) -> Arc<FlowBudget> {
        Arc::new(FlowBudget {
            worker: Arc::clone(self),
            max,
            held: parking_lot::Mutex::new(Held::default()),
        })
    }
}

/// What a sandbox holds of its worker's places.
#[derive(Debug, Default)]
struct Held {
    open: u32,
    /// Those of `open` that are common places.
    common: u32,
    /// Whether it has a part. One that was admitted while the flows of an earlier sandbox still
    /// ended gets its part at the first flow after them.
    part: bool,
}

/// The flows of one sandbox: a bound checked before a task is spent on a flow.
#[derive(Debug)]
pub struct FlowBudget {
    worker: Arc<WorkerBudget>,
    max: u32,
    held: parking_lot::Mutex<Held>,
}

impl FlowBudget {
    /// The flows open.
    pub fn open(&self) -> u32 {
        self.held.lock().open
    }

    /// Takes a flow's place, of the sandbox's part first, or says which bound it is at.
    pub fn take(self: &Arc<Self>) -> Result<FlowPermit, FlowRefusal> {
        let mut held = self.held.lock();
        if held.open >= self.max {
            return Err(FlowRefusal::SandboxFlows);
        }
        let mut free = self.worker.free.lock();
        if !held.part && free.parts > 0 {
            free.parts -= 1;
            held.part = true;
            // What it held until now counts in its part.
            let back = held.common.min(self.worker.part);
            held.common -= back;
            free.common += back;
        }
        let part = if held.part { self.worker.part } else { 0 };
        if held.open - held.common >= part {
            if free.common == 0 {
                return Err(FlowRefusal::WorkerFlows);
            }
            free.common -= 1;
            held.common += 1;
        }
        held.open += 1;
        METRICS.flows_open.inc();
        Ok(FlowPermit {
            budget: Arc::clone(self),
        })
    }
}

impl Drop for FlowBudget {
    fn drop(&mut self) {
        // Every permit holds the budget, so no place is held by now.
        if self.held.get_mut().part {
            self.worker.free.lock().parts += 1;
        }
    }
}

/// One flow's place in its sandbox's budget.
#[derive(Debug)]
pub struct FlowPermit {
    budget: Arc<FlowBudget>,
}

impl Drop for FlowPermit {
    fn drop(&mut self) {
        let mut held = self.budget.held.lock();
        held.open -= 1;
        if held.common > 0 {
            held.common -= 1;
            self.budget.worker.free.lock().common += 1;
        }
        METRICS.flows_open.dec();
    }
}

/// One served admission.
#[derive(Debug)]
pub struct Admission {
    /// Who it is.
    pub identity: wire::AdmissionIdentity,
    /// The listener addresses of the generation's port, one of each family.
    pub listeners: Vec<SocketAddr>,
    /// Its forwards.
    pub forwards: Vec<Forward>,
    /// Its usage baseline, where the admission carried counters.
    pub baseline: Option<Baseline>,
    /// Its flow budget.
    pub flows: Arc<FlowBudget>,
    /// Cancelled when the admission retires: every flow of it ends.
    pub cut: CancellationToken,
    /// How its flows are judged.
    pub judge: Judge,
    /// The bound of its denial log.
    pub denial_log: parking_lot::Mutex<DenialLog>,
    /// Its live flows' sockets, which a live update retags.
    pub sockets: Arc<LiveSockets>,
    /// Where the guest reaches the export server: its gateway's export port, one of each
    /// family; none where the admission serves no export table.
    pub export_guests: Vec<SocketAddr>,
    /// The worker's export server, where the admission has a table.
    pub exports: Option<Arc<ExportService>>,
    /// The bound of the execution's export reads.
    pub export_reads: Arc<tokio::sync::Semaphore>,
    /// The admission a live update replaced this one with: the listeners bound for this one
    /// serve each new flow under the latest.
    pub successor: std::sync::OnceLock<Arc<Admission>>,
}

/// Why an `Admit` is refused before anything is bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdmitRefusal {
    /// No identity, or an empty epoch.
    Identity,
    /// A listener or forward that is not an address and a port.
    Address,
    /// More forwards than an admission takes.
    Forwards,
}

impl AdmitRefusal {
    /// The refusal's text, as the channel's reason.
    pub const fn as_str(&self) -> &'static str {
        match self {
            AdmitRefusal::Identity => "the admission names no identity",
            AdmitRefusal::Address => "a listener or forward is not an address and a port",
            AdmitRefusal::Forwards => "more than 16 forwards",
        }
    }
}

impl Admission {
    /// The admission an `Admit` asks for, judged by `judge`, with the flow places `flows`;
    /// `baseline_ms` is when its counters count from.
    pub fn from_admit(
        admit: &wire::Admit,
        judge: Judge,
        flows: Arc<FlowBudget>,
        baseline_ms: i64,
    ) -> Result<Admission, AdmitRefusal> {
        let identity = admit.identity.clone().ok_or(AdmitRefusal::Identity)?;
        if identity.network_epoch.is_empty() {
            return Err(AdmitRefusal::Identity);
        }
        let listeners = admit
            .listeners
            .iter()
            .map(socket_of)
            .collect::<Option<Vec<_>>>()
            .ok_or(AdmitRefusal::Address)?;
        if admit.forwards.len() > MAX_FORWARDS {
            return Err(AdmitRefusal::Forwards);
        }
        let forwards = admit
            .forwards
            .iter()
            .map(|forward| {
                Some(Forward {
                    guest: socket_of(forward.guest.as_ref()?)?,
                    host: socket_of(forward.host.as_ref()?)?,
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(AdmitRefusal::Address)?;
        let export_guests = admit
            .exports
            .iter()
            .flat_map(|exports| exports.guests.iter())
            .map(socket_of)
            .collect::<Option<Vec<_>>>()
            .ok_or(AdmitRefusal::Address)?;
        Ok(Admission {
            listeners,
            forwards,
            baseline: admit.counters.as_ref().map(|counters| Baseline {
                counters: Counters::of(counters),
                since_ms: baseline_ms,
            }),
            flows,
            cut: CancellationToken::new(),
            judge,
            identity,
            denial_log: parking_lot::Mutex::new(DenialLog::new(tokio::time::Instant::now())),
            sockets: LiveSockets::new(),
            export_guests,
            exports: None,
            export_reads: Arc::new(tokio::sync::Semaphore::new(READS_PER_EXECUTION)),
            successor: std::sync::OnceLock::new(),
        })
    }

    /// The admission that serves now in place of `admission`: the last of its successors, or
    /// itself where no live update replaced it.
    pub fn current(admission: &Arc<Admission>) -> Arc<Admission> {
        let mut current = Arc::clone(admission);
        while let Some(next) = current.successor.get() {
            let next = Arc::clone(next);
            current = next;
        }
        current
    }

    /// Whether `destination` is where the guest reaches the export server.
    pub fn is_export_server(&self, destination: SocketAddr) -> bool {
        self.exports.is_some() && self.export_guests.contains(&destination)
    }

    /// The key.
    pub fn key(&self) -> AdmissionKey {
        AdmissionKey {
            epoch: self.identity.network_epoch.clone(),
            mark: self.identity.mark,
        }
    }

    /// The execution.
    pub fn execution(&self) -> ExecutionKey {
        ExecutionKey {
            epoch: self.identity.network_epoch.clone(),
            sandbox: self.identity.sandbox_id.clone(),
            generation: self.identity.generation,
        }
    }

    /// The forward a guest flow to `destination` takes, if any.
    pub fn forward_of(&self, destination: SocketAddr) -> Option<&Forward> {
        self.forwards
            .iter()
            .find(|forward| forward.guest == destination)
    }

    /// Whether `destination` is one of the admission's own listeners, which no flow may reach.
    pub fn is_listener(&self, destination: SocketAddr) -> bool {
        self.listeners.contains(&destination)
    }
}

#[cfg(test)]
#[path = "admission.test.rs"]
pub(crate) mod tests;
