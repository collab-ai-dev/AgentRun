//! The admissions a worker serves: one lifetime of one sandbox run's permission to use the
//! network, named by a mark within a network epoch. Each holds its listeners' addresses, the servers
//! its guest reaches, its usage baseline, its places among the worker's and the token that cuts its
//! flows. A live update gives it another identity and policy, and everything else stays.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use agentrun_node_channel::net::v1 as wire;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::audit::{AuditSubject, DenialLog, Subject};
use crate::exports::{ExportService, READS_PER_EXECUTION};
use crate::judge::{Judge, socket_of};
use crate::live::{LiveSockets, SocketTagger};
use crate::places::SandboxPlaces;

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

/// The DNS queries of one sandbox that wait for an answer at once.
pub const QUERIES_PER_SANDBOX: usize = 64;

/// The places of one sandbox among the worker's.
#[derive(Clone, Debug)]
pub struct Budget {
    /// Its flows.
    pub flows: Arc<SandboxPlaces>,
    /// Its UDP tuples, open or cooling.
    pub tuples: Arc<SandboxPlaces>,
    /// Its DNS queries over UDP that wait for an answer: none of them takes a flow's place, so
    /// slow servers hold up no flow.
    pub queries: Arc<tokio::sync::Semaphore>,
}

impl Budget {
    /// The budget of a sandbox that holds at most `flows` and `tuples`.
    pub fn new(flows: Arc<SandboxPlaces>, tuples: Arc<SandboxPlaces>) -> Self {
        Budget {
            flows,
            tuples,
            queries: Arc::new(tokio::sync::Semaphore::new(QUERIES_PER_SANDBOX)),
        }
    }

    /// The sandbox is gone: its parts are for the next one.
    pub fn leave(&self) {
        self.flows.leave();
        self.tuples.leave();
    }
}

/// Under what an admission's flows run: who it is, and the policy they are judged by. A live
/// update replaces it.
#[derive(Debug)]
pub struct Binding {
    /// Who the admission is: its mark is on every socket.
    pub identity: wire::AdmissionIdentity,
    /// What its audit records say of it.
    pub subject: Subject,
    /// How its flows are judged.
    pub judge: Judge,
    /// The bound of its denial log.
    pub denial_log: parking_lot::Mutex<DenialLog>,
}

impl Binding {
    /// `identity`, its flows judged by `judge`.
    pub fn new(identity: wire::AdmissionIdentity, judge: Judge) -> Self {
        let tenant = agentrun_identity::SandboxId::parse(&identity.sandbox_id)
            .map(|id| id.tenant().as_str().to_owned())
            .unwrap_or_default();
        let subject = Subject(Arc::new(AuditSubject {
            sandbox: identity.sandbox_id.clone(),
            tenant,
            run: identity.generation,
            admission: identity.admission,
            policy: identity.policy_digest.clone(),
        }));
        Binding {
            identity,
            subject,
            judge,
            denial_log: parking_lot::Mutex::new(DenialLog::new(tokio::time::Instant::now())),
        }
    }

    /// The key.
    pub fn key(&self) -> AdmissionKey {
        AdmissionKey {
            epoch: self.identity.network_epoch.clone(),
            mark: self.identity.mark,
        }
    }
}

/// The servers of the node that an admission's guest reaches past every policy.
#[derive(Clone, Debug, Default)]
pub struct Servers {
    /// Its forwards.
    pub forwards: Vec<Forward>,
    /// Where the guest reaches the export server: its gateway's export port, one of each
    /// family; none where the admission serves no export table.
    pub export_guests: Vec<SocketAddr>,
    /// The worker's export server, where the admission has a table.
    pub exports: Option<Arc<ExportService>>,
}

/// One served admission.
#[derive(Debug)]
pub struct Admission {
    /// The listener addresses of the generation's port, one of each family.
    pub listeners: Vec<SocketAddr>,
    /// The guest's TAP in the hub.
    pub interface: String,
    /// The servers its guest reaches; an admission stated again may bring others.
    pub servers: std::sync::RwLock<Arc<Servers>>,
    /// Its usage baseline, where the admission carried counters.
    pub baseline: Option<Baseline>,
    /// Its places.
    pub budget: Budget,
    /// Cancelled when the admission retires: every flow of it ends.
    pub cut: CancellationToken,
    /// What its flows run under, and their sockets, which a live update moves.
    pub sockets: Arc<LiveSockets>,
    /// The bound of the execution's export reads.
    pub export_reads: Arc<tokio::sync::Semaphore>,
    /// Everything that runs for the admission: its listeners, its flows and what they started.
    /// Once it is cut and the last of them ended, no socket of it is left.
    pub tasks: TaskTracker,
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
    /// A forward to a server that is not on the node's loopback.
    ForwardServer,
    /// Two servers at one address of the guest's.
    TwoServers,
    /// A limit of no open flow, which is no limit: a guest with no network has no admission.
    NoFlow,
}

impl AdmitRefusal {
    /// The refusal's text, as the channel's reason.
    pub const fn as_str(&self) -> &'static str {
        match self {
            AdmitRefusal::Identity => "the admission names no identity",
            AdmitRefusal::Address => "a listener or forward is not an address and a port",
            AdmitRefusal::Forwards => "more than 16 forwards",
            AdmitRefusal::ForwardServer => "a forward's server is not on the node's loopback",
            AdmitRefusal::TwoServers => "two servers at one of the guest's addresses",
            AdmitRefusal::NoFlow => "a limit of 0 open flows",
        }
    }
}

impl Admission {
    /// The admission an `Admit` asks for, judged by `judge`, with the places of `budget`, whose
    /// sockets `tagger` marks; `baseline_ms` is when its counters count from. The servers of its
    /// `exports` are those of the worker's export server.
    pub fn from_admit(
        admit: &wire::Admit,
        judge: Judge,
        budget: Budget,
        exports: &Arc<ExportService>,
        tagger: Arc<SocketTagger>,
        baseline_ms: i64,
    ) -> Result<Admission, AdmitRefusal> {
        let identity = admit.identity.clone().ok_or(AdmitRefusal::Identity)?;
        if identity.network_epoch.is_empty() {
            return Err(AdmitRefusal::Identity);
        }
        if admit.open_flows == Some(0) {
            return Err(AdmitRefusal::NoFlow);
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
        let on_loopback = |forward: &Forward| match forward.host.ip() {
            IpAddr::V4(host) => host.is_loopback(),
            IpAddr::V6(_) => false,
        };
        if !forwards.iter().all(on_loopback) {
            return Err(AdmitRefusal::ForwardServer);
        }
        let export_guests = admit
            .exports
            .iter()
            .flat_map(|exports| exports.guests.iter())
            .map(socket_of)
            .collect::<Option<Vec<_>>>()
            .ok_or(AdmitRefusal::Address)?;
        let named = || {
            forwards
                .iter()
                .map(|f| f.guest)
                .chain(export_guests.iter().copied())
        };
        let hosts = forwards.iter().map(|forward| forward.host);
        if named().chain(hosts).any(|address| address.port() == 0) {
            return Err(AdmitRefusal::Address);
        }
        if (named().enumerate()).any(|(at, guest)| named().take(at).any(|other| other == guest)) {
            return Err(AdmitRefusal::TwoServers);
        }
        Ok(Admission {
            listeners,
            interface: admit.interface.clone(),
            servers: std::sync::RwLock::new(Arc::new(Servers {
                forwards,
                export_guests,
                exports: admit.exports.as_ref().map(|_| Arc::clone(exports)),
            })),
            baseline: admit.counters.as_ref().map(|counters| Baseline {
                counters: Counters::of(counters),
                since_ms: baseline_ms,
            }),
            budget,
            cut: CancellationToken::new(),
            sockets: LiveSockets::new(Binding::new(identity, judge), tagger),
            export_reads: Arc::new(tokio::sync::Semaphore::new(READS_PER_EXECUTION)),
            tasks: TaskTracker::new(),
        })
    }

    /// What its flows run under now.
    pub fn binding(&self) -> Arc<Binding> {
        self.sockets.binding()
    }

    /// The mark of the sockets it makes now.
    pub fn mark(&self) -> u32 {
        self.binding().identity.mark
    }

    /// The servers its guest reaches now.
    pub fn servers(&self) -> Arc<Servers> {
        let servers = self.servers.read();
        Arc::clone(&servers.unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// Its guest reaches `servers` from now on.
    pub fn reach(&self, servers: Arc<Servers>) {
        let held = self.servers.write();
        *held.unwrap_or_else(std::sync::PoisonError::into_inner) = servers;
    }

    /// The export server, where `destination` is where the guest reaches it.
    pub fn export_server(&self, destination: SocketAddr) -> Option<Arc<ExportService>> {
        let servers = self.servers();
        let reached = servers.export_guests.contains(&destination);
        servers.exports.clone().filter(|_| reached)
    }

    /// The key.
    pub fn key(&self) -> AdmissionKey {
        self.binding().key()
    }

    /// The execution.
    pub fn execution(&self) -> ExecutionKey {
        let binding = self.binding();
        ExecutionKey {
            epoch: binding.identity.network_epoch.clone(),
            sandbox: binding.identity.sandbox_id.clone(),
            generation: binding.identity.generation,
        }
    }

    /// The forward a guest flow to `destination` takes, if any.
    pub fn forward_of(&self, destination: SocketAddr) -> Option<Forward> {
        let servers = self.servers();
        let mut forwards = servers.forwards.iter();
        forwards
            .find(|forward| forward.guest == destination)
            .copied()
    }

    /// Whether `destination` is at an address of the admission's own listeners, which no flow may
    /// reach: the listeners of the other admissions are there too, each at its port.
    pub fn is_listener(&self, destination: SocketAddr) -> bool {
        let mut listeners = self.listeners.iter();
        listeners.any(|listener| listener.ip() == destination.ip())
    }
}

#[cfg(test)]
#[path = "admission.test.rs"]
pub(crate) mod tests;
