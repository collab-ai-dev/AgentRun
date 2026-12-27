//! The node's native network, composed in the control process: the hub and the tables it
//! claims at start, the slot stock and its refill workers, each run's slot, the policy table's
//! bindings, the gates of each admission, the egress workers' feeds, the sweep of retired
//! generations and the link to the network process.
//!
//! - **Start** ([`NativeHost::claim`]): under the host's claim lock the node reads every claim
//!   table, refuses a range or account another node holds and a policy table whose node derives
//!   its tag, installs its claim table, makes or ensures the hub, and installs the policy table
//!   over what is there.
//! - **Composition** ([`NativeNetwork::compose`]): the slots an earlier process recorded are
//!   taken over, the hub is sealed to them and the policy table to no binding (each admission
//!   the engine restates binds its run again), and the network plane's admissions are routed
//!   to the egress workers' feeds.
//! - **A start** is lent its slot's TAP queue ([`NetworkPlane::lend`]): the run claims a slot
//!   (ready, built under an inline permit, or waited for), its facts reach the plane, and its
//!   policy is bound. The admission's execution is placed in an egress worker group before
//!   anything records it open ([`NetworkPlane::assign`]); once it is recorded open the
//!   admission is queued on its group's feed and its gates open, the hub's then the host's.
//! - **A close** shuts the gates, the hub's then the host's, and queues the `Retire`; the slot
//!   goes back to the stock at the run's release (or when its row ends, is removed or pauses),
//!   ready once the worker confirmed the retirement.
//! - **Threads**: the refill workers, the sweep (a pass when it is due, a failed one again a
//!   second later), and the maintenance pass that dials each group's feed again and releases
//!   the slots of runs that no longer have a row.

pub mod feed;
pub mod flows;
pub mod kernel;
pub mod slots;

use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_error::BoxError;
use agentrun_identity::{
    BackendId, ExecutionId, NodeId, OperationId, SandboxId, SemanticDigest, Uuid,
};
use agentrun_net::nft::model::Transaction;
use agentrun_net::{
    AdmissionMark, Binding, FragmentLimits, GATEWAY_MAC, GUEST_MAC, GuestLink, Halved, HostNames,
    HubLimits, HubPlan, HubSettings, HubTables, Ipam, IpamSettings, LiveBinding, MarkRange,
    PolicyTable, PolicyTableSettings, Refusal, Remnant, SlotGeneration, StockSettings, SweepPass,
    TrustedDirect, host_gate, in_halves,
};
use agentrun_network_policy::{CanonicalPolicy, Cidr, PolicyDigest};
use agentrun_node::egress::{EgressSupervisor, ExecutionKey};
use agentrun_node::subsystems::{
    EgressAdmission, HeldSlot, LentNetwork, NativeGuest, NetPlane, NetworkPlane, PolicyEvidence,
    PolicyStep, PolicyTransfer,
};
use agentrun_node::{StandingBinding, StandingSlot};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_config::NodeConfiguration;
use agentrun_node_store::{NodeState, RowChange, RowObserver};
use agentrun_vmm_driver::{EndpointKind, EndpointOwner};
use ahash::AHashMap;
use parking_lot::Mutex;
use sha2::{Digest as _, Sha256};

use crate::error::{DaemonError, Result};
use crate::topology::SlotTopology;

pub use feed::{EgressFeeds, management_socket};
pub use kernel::{HubKernel, SlotQueue};
pub use slots::{Claimed, STOCK_RECORD, SlotBook, SlotSettings, TakenOver};

/// How long a VM's start waits for a slot when none is ready and no inline build is permitted.
pub const LEND_BOUND: Duration = Duration::from_secs(10);

/// The delay after the sweep before a generation's addresses are given out again.
pub const REUSE_DELAY: Duration = Duration::from_secs(30);

/// The failed transactions after which a pass leaves the elements it has not come to for the
/// next one: enough to find four generations that fail among the 16 of a transaction, and an end
/// where none goes through.
const ELEMENT_FAILURES: usize = 25;

/// How often the purge at start is tried before the start is refused.
const PURGE_TRIES: u32 = 3;

/// The period of the maintenance pass.
pub const MAINTAIN_EVERY: Duration = Duration::from_secs(1);

/// How often the maintenance pass looks for slots of runs that have no row.
pub const ORPHANS_EVERY: Duration = Duration::from_secs(5);

/// The longest a refill worker sleeps between steps.
const WORKER_NAP: Duration = Duration::from_millis(100);

/// How long a worker's acknowledgement is waited for at least once a live update is committed or
/// given up, whatever its caller's budget left: the other way out of a commit is a closed network.
const SETTLING_WAIT: Duration = Duration::from_secs(1);

/// The threads that release the slots of ended runs. Each waits for the kernel most of its
/// time, so the transactions of runs that end together join into fewer.
const RELEASE_WORKERS: usize = 4;

/// A policy the node can enforce: the composition an admission's digest names, its effective
/// digest (which names its kernel chains) and what its worker judges with.
#[derive(Clone, Debug)]
pub struct ResolvedPolicy {
    /// The effective digest.
    pub effective: PolicyDigest,
    /// The restrictions.
    pub restrictions: Vec<Arc<CanonicalPolicy>>,
    /// The grants; none where the selection names none.
    pub grants: Option<Vec<Arc<CanonicalPolicy>>>,
    /// Whether the profile inspects.
    pub inspected: bool,
    /// The network's DNS servers; none asks the node's resolver.
    pub dns: Vec<SocketAddr>,
}

impl ResolvedPolicy {
    /// What a worker is sent before the first admission of `digest` on a connection: the
    /// content of each component, then the binding under `digest`.
    pub fn messages(&self, digest: &str) -> Vec<wire::to_net::Message> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for policy in self.restrictions.iter().chain(self.grants.iter().flatten()) {
            if seen.insert(*policy.digest()) {
                out.push(wire::to_net::Message::PolicyContent(wire::PolicyContent {
                    digest: policy.digest().to_string(),
                    canonical: policy.canonical_bytes().as_bytes().to_vec(),
                }));
            }
        }
        out.push(wire::to_net::Message::PolicyBinding(wire::PolicyBinding {
            digest: digest.to_owned(),
            restrictions: self
                .restrictions
                .iter()
                .map(|policy| policy.digest().to_string())
                .collect(),
            has_grants: self.grants.is_some(),
            grants: self
                .grants
                .iter()
                .flatten()
                .map(|policy| policy.digest().to_string())
                .collect(),
            inspection: self.inspected,
            dns: self
                .dns
                .iter()
                .map(|server| wire::Listener {
                    address: match server.ip() {
                        IpAddr::V4(v4) => v4.octets().to_vec(),
                        IpAddr::V6(v6) => v6.octets().to_vec(),
                    },
                    port: u32::from(server.port()),
                })
                .collect(),
        }));
        out
    }

    fn binding(&self, generation: SlotGeneration) -> Binding {
        Binding {
            generation,
            digest: self.effective,
            restrictions: self.restrictions.clone(),
            grants: self.grants.clone(),
        }
    }
}

/// Where the policies admissions name are resolved: a digest the source cannot resolve leaves
/// its run's slot denied (no dispatch element), and its worker refuses the admission.
pub trait PolicySource: Send + Sync {
    /// The policy an admission's digest names.
    fn resolve(&self, digest: &str) -> Option<ResolvedPolicy>;
}

/// A source that resolves nothing: every native run stays denied.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoPolicies;

impl PolicySource for NoPolicies {
    fn resolve(&self, _digest: &str) -> Option<ResolvedPolicy> {
        None
    }
}

/// The node's policy catalog as the native network's source: an admission's digest is the
/// effective digest its start bound in the catalog, and resolves to that binding's composition
/// while the catalog holds every content it names.
#[derive(Clone, Debug)]
pub struct CatalogPolicies {
    catalog: agentrun_node::policies::PolicyCatalog,
}

impl CatalogPolicies {
    /// The source over `catalog`.
    pub fn new(catalog: agentrun_node::policies::PolicyCatalog) -> Self {
        CatalogPolicies { catalog }
    }
}

impl PolicySource for CatalogPolicies {
    fn resolve(&self, digest: &str) -> Option<ResolvedPolicy> {
        let bound = self.catalog.binding(digest)?;
        Some(ResolvedPolicy {
            effective: bound.effective,
            restrictions: bound.restrictions,
            grants: bound.grants,
            inspected: bound.inspected,
            dns: bound.dns,
        })
    }
}

/// What the native network is built from, derived from the node file.
#[derive(Clone, Debug)]
pub struct NativeSettings {
    /// The node's host-wide names.
    pub names: HostNames,
    /// The hub's plan.
    pub plan: HubPlan,
    /// The hub's tables.
    pub hub: HubSettings,
    /// The policy table's settings.
    pub policy: PolicyTableSettings,
    /// The IPAM.
    pub ipam: IpamSettings,
    /// The slot stock.
    pub slots: SlotSettings,
    /// The admission marks.
    pub marks: MarkRange,
    /// The network process's account.
    pub net_uid: u32,
    /// The host's claim lock directory.
    pub claim_directory: PathBuf,
}

fn invalid(key: &str, reason: impl std::fmt::Display) -> DaemonError {
    DaemonError::refused(format!("{key}: {reason}"))
}

impl NativeSettings {
    /// The settings of node `node` as `configuration` shapes them, its marks `(prefix, mask)`.
    pub fn of(
        configuration: &NodeConfiguration,
        node: NodeId,
        marks: (u32, u32),
    ) -> Result<NativeSettings> {
        let native = &configuration.network.native;
        let names = HostNames::new(node);
        let profile = native.guest_profile;
        let cidr = |key: &str, text: &str| Cidr::parse(text).map_err(|error| invalid(key, error));
        let link = |key: &str, text: &str| {
            GuestLink::of(cidr(key, text)?).map_err(|error| invalid(key, error))
        };
        let ipv4 = profile
            .ipv4()
            .then(|| link("network.native.guest_ipv4_cidr", &native.guest_ipv4_cidr))
            .transpose()?;
        let ipv6 = profile
            .ipv6()
            .then(|| link("network.native.guest_ipv6_cidr", &native.guest_ipv6_cidr))
            .transpose()?;
        let ipv4_pool = profile
            .ipv4()
            .then(|| cidr("network.native.ipv4_cidr", &native.ipv4_cidr))
            .transpose()?;
        let ipv6_pool = profile
            .ipv6()
            .then(|| cidr("network.native.ipv6_cidr", &native.ipv6_cidr))
            .transpose()?;
        let pools: Vec<Cidr> = ipv4_pool.into_iter().chain(ipv6_pool).collect();
        let marks = MarkRange::new(marks.0, marks.1)
            .map_err(|error| invalid("network.native.marks", error))?;
        let pool = &configuration.pool;
        let ipam = IpamSettings {
            ipv4_pool,
            ipv6_pool,
            max_network_slots: u32::try_from(configuration.admission.max_network_slots)
                .unwrap_or(u32::MAX),
            pooled_jails: pool
                .process
                .high_watermark
                .saturating_add(pool.slot.high_watermark),
            reuse_delay: REUSE_DELAY,
        };
        let uplink = Ipam::new(&ipam)
            .map_err(|error| invalid("network.native", error))?
            .uplink();
        if !native.trusted_direct.is_empty() {
            tracing::warn!(
                "network.native.trusted_direct names networks without ports: no direct route is installed"
            );
        }
        let plan = HubPlan {
            names: names.clone(),
            mtu: native.mtu,
            uplink,
            ipv4,
            ipv6,
            pools: pools.clone(),
            fragments: FragmentLimits::default(),
        };
        let network = &configuration.network;
        let deny = agentrun_net::deny_set_from_files(
            network.internal_allow_file.as_deref(),
            network.deny_always_file.as_deref(),
        )
        .map_err(|error| invalid("network.deny_always_file", error))?;
        let policy = PolicyTableSettings {
            names: names.clone(),
            pools: pools.clone(),
            masquerade_v4: true,
            masquerade_v6: true,
            nat64: Vec::new(),
            deny: Arc::new(deny),
        };
        let hub = HubSettings {
            names: names.clone(),
            ipv4,
            ipv6,
            marks,
            direct: TrustedDirect::default(),
            limits: HubLimits {
                flows_per_second: native.hub.flows_per_second,
                flow_burst: native.hub.flow_burst,
                ..HubLimits::default()
            },
        };
        let stock = StockSettings {
            low_watermark: pool.slot.low_watermark as usize,
            high_watermark: pool.slot.high_watermark as usize,
            refill_workers: pool.slot.refill_workers as usize,
            inline_builds: pool.slot.inline_builds as usize,
        };
        let slots = SlotSettings {
            mtu: native.mtu,
            stock,
            plan: plan_digest(&plan),
            record: configuration.node.system_dir.join(STOCK_RECORD),
        };
        Ok(NativeSettings {
            names,
            plan,
            hub,
            policy,
            ipam,
            slots,
            marks,
            net_uid: native.net_uid.unwrap_or(0),
            claim_directory: native
                .claim_directory
                .clone()
                .unwrap_or_else(|| configuration.node.run_dir.join("claims")),
        })
    }
}

impl NativeSettings {
    /// What a VM of this network is given: the guest's MAC with one queue pair, and the guest
    /// link of the plan (a /30 and a /126) with the gateway of the first family present, IPv4
    /// first, as its resolver: the hub sends a guest's port 53 to its listeners whatever address
    /// it asks.
    pub fn native_guest(&self) -> Result<NativeGuest> {
        let mac = agentrun_vmm_ir::MacAddress::new(GUEST_MAC)
            .map_err(|error| invalid("network.native", error))?;
        let family = |link: &GuestLink, prefix: u8| agentrun_vmm_driver::GuestFamily {
            address: link.guest,
            prefix,
            gateway: link.gateway,
        };
        let ipv4 = self.plan.ipv4.as_ref().map(|link| family(link, 30));
        let ipv6 = self.plan.ipv6.as_ref().map(|link| family(link, 126));
        let dns = ipv4.or(ipv6).map(|family| family.gateway);
        Ok(NativeGuest {
            nic: agentrun_vmm_ir::Nic {
                mac,
                queue_pairs: 1,
            },
            network: agentrun_vmm_driver::GuestNetwork {
                mtu: self.plan.mtu,
                gateway_mac: GATEWAY_MAC,
                ipv4,
                ipv6,
                dns,
            },
        })
    }
}

/// The digest of what a slot's build depends on: the node's tag, the MTU, the guest links and
/// the transit pools. A recorded slot of another digest is destroyed, not taken over.
pub fn plan_digest(plan: &HubPlan) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"agentrun-slot-plan\0\x01");
    hasher.update(plan.names.tag().as_str().as_bytes());
    hasher.update(plan.mtu.to_be_bytes());
    for link in [plan.ipv4, plan.ipv6] {
        match link {
            Some(link) => hasher.update(format!("{}/{};", link.guest, link.gateway)),
            None => hasher.update(b"-;"),
        }
    }
    for pool in &plan.pools {
        hasher.update(format!("{pool};"));
    }
    hex::encode(hasher.finalize())
}

/// What the start's claim step built: the hub's kernel, its tables and the policy table.
pub struct NativeHost {
    settings: NativeSettings,
    kernel: Arc<dyn HubKernel>,
}

impl std::fmt::Debug for NativeHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeHost")
            .field("hub", &self.settings.names.hub())
            .finish_non_exhaustive()
    }
}

impl NativeHost {
    /// A host whose kernel is `kernel` (a test's), with its tables installed over it.
    pub fn over(settings: NativeSettings, kernel: Arc<dyn HubKernel>) -> Result<NativeHost> {
        let host = NativeHost { settings, kernel };
        host.install_tables()?;
        Ok(host)
    }

    fn install_tables(&self) -> Result<()> {
        let table = PolicyTable::new(self.settings.policy.clone());
        self.kernel
            .root(&table.install(), "the policy table's install")
            .map_err(|error| DaemonError::component("install the native policy table", error))
    }

    /// The start step that claims the node's marks and installs the native policy table: under
    /// the host's claim lock, the claim tables and policy tables of every node are read, a
    /// conflicting claim or tag refuses the start, the node's claim table is installed, then
    /// the hub is made or ensured and the policy table installed. None where native networking
    /// is off.
    pub fn claim(
        configuration: &NodeConfiguration,
        node: &NodeId,
        marks: (u32, u32),
    ) -> Result<Option<NativeHost>> {
        if !configuration.network.native.enabled {
            return Ok(None);
        }
        let settings = NativeSettings::of(configuration, node.clone(), marks)?;
        claim_on_host(settings).map(Some)
    }

    /// The node's names.
    pub fn names(&self) -> &HostNames {
        &self.settings.names
    }

    /// The digest of the node's deny set, which every effective digest names.
    pub fn deny_set_digest(&self) -> [u8; 32] {
        self.settings.policy.deny.digest()
    }

    /// The node's check of a network's DNS servers: none inside its deny set (judged under the
    /// well-known NAT64 prefix), none an address the node holds.
    pub fn server_check(&self) -> Result<agentrun_node::policies::ServerCheck> {
        let nat64 =
            agentrun_network_policy::Cidr::parse(agentrun_network_policy::Nat64Prefix::WELL_KNOWN)
                .and_then(agentrun_network_policy::Nat64Prefix::new)
                .map_err(|error| DaemonError::refused(format!("the NAT64 prefix: {error}")))?;
        let denials =
            agentrun_egress::Denials::new((*self.settings.policy.deny).clone(), vec![nat64]);
        Ok(agentrun_node::policies::ServerCheck(Arc::new(
            move |servers: &[std::net::SocketAddr]| {
                agentrun_egress::servers::check_servers(
                    servers,
                    &denials,
                    agentrun_egress::sys::node_holds,
                )
                .map_err(|(server, refusal)| format!("{server}: {}", refusal.as_str()))
            },
        )))
    }
}

#[cfg(not(target_os = "linux"))]
fn claim_on_host(_settings: NativeSettings) -> Result<NativeHost> {
    Err(crate::error::UnsupportedSnafu {
        what: "native networking",
    }
    .build())
}

#[cfg(target_os = "linux")]
fn claim_on_host(settings: NativeSettings) -> Result<NativeHost> {
    use agentrun_net::{Claim, ClaimDecision, claim_install};
    use std::os::fd::AsFd as _;

    let dir = &settings.claim_directory;
    std::fs::create_dir_all(dir).map_err(|error| DaemonError::io("create", dir, error))?;
    let lock_path = dir.join("startup.lock");
    // Opened create, read-write, never truncated and never removed: a recreated file is
    // another lock.
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .map_err(|error| DaemonError::io("open the claim lock", &lock_path, error))?;
    rustix::fs::flock(lock.as_fd(), rustix::fs::FlockOperation::LockExclusive)
        .map_err(|errno| DaemonError::io("take the claim lock", &lock_path, errno.into()))?;
    let tables = list_tables()?;
    let names: Vec<&str> = tables.iter().map(|(name, _)| name.as_str()).collect();
    if let Some(table) = settings.names.tag_conflict(names.iter().copied()) {
        return Err(DaemonError::refused(format!(
            "the policy table {table} of another node derives this node's hub tag"
        )));
    }
    let claim = Claim {
        node: settings.names.node().clone(),
        range: settings.marks,
        net_uid: settings.net_uid,
    };
    let decision = claim
        .decide(
            tables
                .iter()
                .map(|(name, comment)| (name.as_str(), comment.as_deref())),
        )
        .map_err(boxed_net("claim the node's marks"))?;
    let tables = HubTables::new(settings.hub.clone());
    let kernel = kernel::LinuxHub::ensure(&settings.plan, &tables)
        .map_err(|error| DaemonError::component("make or ensure the hub", error))?;
    kernel
        .root(&claim_install(&settings.names, &claim), "the claim table")
        .map_err(|error| DaemonError::component("install the claim table", error))?;
    drop(lock);
    tracing::info!(
        recovered = decision == ClaimDecision::Recover,
        hub = %settings.names.hub(),
        "the node's marks are claimed and its hub is ensured"
    );
    NativeHost::over(settings, Arc::new(kernel))
}

#[cfg(target_os = "linux")]
fn boxed_net(what: &'static str) -> impl FnOnce(agentrun_net::NetError) -> DaemonError {
    move |error| DaemonError::component(what, BoxError::new(error))
}

/// Every `inet` table on the host with its comment, as `nft -j list tables` lists them.
#[cfg(target_os = "linux")]
fn list_tables() -> Result<Vec<(String, Option<String>)>> {
    let mut command = std::process::Command::new("nft");
    command.args(["-j", "list", "tables"]);
    let output = crate::systemd::without_inherited(&mut command)
        .output()
        .map_err(|error| DaemonError::io("run", "nft", error))?;
    if !output.status.success() {
        return Err(DaemonError::refused(format!(
            "nft -j list tables answered {}",
            output.status
        )));
    }
    parse_tables(&output.stdout)
}

/// The `inet` tables of an `nft -j list tables` listing, with their comments.
pub fn parse_tables(json: &[u8]) -> Result<Vec<(String, Option<String>)>> {
    let listing: serde_json::Value = serde_json::from_slice(json)
        .map_err(|error| DaemonError::refused(format!("the nft listing: {error}")))?;
    let entries = listing
        .get("nftables")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(entries
        .iter()
        .filter_map(|entry| entry.get("table"))
        .filter(|table| table.get("family").and_then(serde_json::Value::as_str) == Some("inet"))
        .filter_map(|table| {
            let name = table.get("name")?.as_str()?.to_owned();
            let comment = table
                .get("comment")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            Some((name, comment))
        })
        .collect())
}

/// A run's policy as the policy table holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Bound {
    /// The run, by its generation.
    run: u64,
    generation: SlotGeneration,
    digest: String,
}

/// A run whose row says its VM is gone: the slot of that run goes back, and of none after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EndedRun {
    sandbox: SandboxId,
    /// The run, by its generation.
    run: u64,
}

/// A run bound again at the start: what the seals write for it.
struct LiveRun {
    sandbox: SandboxId,
    bound: Bound,
    binding: Binding,
    inspected: bool,
    new_flows_per_sec: Option<u32>,
}

/// The runs of `standing` whose slot is held again and whose policy resolves now.
fn live_bindings(
    slots: &SlotBook,
    policies: &dyn PolicySource,
    standing: &[StandingBinding],
) -> Vec<LiveRun> {
    let live = standing.iter().filter_map(|run| {
        let (sandbox, digest) = (run.sandbox, &run.policy_digest);
        let (_, claimed) = slots
            .claimed(&sandbox)
            .filter(|(held_by, _)| *held_by == run.generation)?;
        let Some(policy) = policies.resolve(digest) else {
            tracing::warn!(%sandbox, %digest, "a live run's policy resolves to nothing at the start: it stays denied until its admission is told again");
            return None;
        };
        Some(LiveRun {
            sandbox,
            bound: Bound {
                run: run.generation,
                generation: claimed.generation,
                digest: digest.clone(),
            },
            binding: policy.binding(claimed.generation),
            inspected: policy.inspected,
            new_flows_per_sec: run.new_flows_per_sec,
        })
    });
    live.collect()
}

/// What the refused deletes name.
fn named(refused: &[Refusal]) -> BTreeSet<Remnant> {
    refused.iter().map(|refusal| refusal.remnant).collect()
}

/// The purge at start: the conntrack entries no slot taken over accounts for go before a
/// generation is given out, whose zone or addresses they would meet. An entry the kernel does
/// not delete holds back its zone or its addresses alone. A purge that cannot tell what is left
/// is tried again a few times; then the start is refused, as where a table is not sealed.
fn purge_stale(slots: &SlotBook, kernel: &dyn HubKernel) -> Result<()> {
    let (purge, uplink) = slots.purge();
    let mut tries = 1;
    loop {
        match kernel.purge(&purge, &uplink) {
            Ok(purged) => {
                tracing::info!(
                    purged = purged.deleted,
                    "the conntrack entries no slot accounts for are purged"
                );
                if let Some(first) = purged.refused.first() {
                    let held_back = slots.hold_back(&purged.refused);
                    tracing::warn!(
                        entries = purged.refused.len(),
                        ?first,
                        held_back,
                        "the kernel did not delete every stale conntrack entry: the zones and addresses of the rest are not given out until a later sweep removes them"
                    );
                }
                return Ok(());
            }
            Err(error) if tries < PURGE_TRIES => {
                tracing::warn!(%error, tries, "the purge at start failed: it is tried again");
                tries += 1;
            }
            Err(error) => {
                return Err(DaemonError::component(
                    "purge the stale conntrack entries",
                    error,
                ));
            }
        }
    }
}

/// The native network of the control process.
pub struct NativeNetwork {
    names: HostNames,
    marks: MarkRange,
    net: Arc<NetPlane>,
    topology: Arc<SlotTopology>,
    kernel: Arc<dyn HubKernel>,
    tables: HubTables,
    policy: Mutex<PolicyTable>,
    policies: Arc<dyn PolicySource>,
    slots: Arc<SlotBook>,
    feeds: Arc<EgressFeeds>,
    bound: Mutex<AHashMap<SandboxId, Bound>>,
    /// Slots whose run's row ended, went or paused with no VM held: released off the commit path.
    releases: Mutex<Option<mpsc::Sender<EndedRun>>>,
    released: Mutex<Option<mpsc::Receiver<EndedRun>>>,
    stopping: Arc<AtomicBool>,
    threads: Mutex<Vec<JoinHandle<()>>>,
    refill_workers: usize,
    /// The NIC and guest link of this network's VMs.
    guest: NativeGuest,
    /// What the last look at the hub's connection tracking table found.
    flows: flows::FlowWatch,
}

impl std::fmt::Debug for NativeNetwork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeNetwork")
            .field("hub", &self.names.hub())
            .field("slots", &self.slots)
            .finish_non_exhaustive()
    }
}

/// States to the plane the facts of every slot a run holds again after the start's takeover:
/// the node restates its open admissions before any run claims its slot again, and a run that
/// claims the slot it held tells nothing new, so without this every restated `Admit` named no
/// hub and its worker refused it. Answers the slots stated.
pub(crate) fn state_held_slots(slots: &SlotBook, topology: &SlotTopology) -> usize {
    slots
        .holders()
        .into_iter()
        .filter_map(|(sandbox, _)| {
            slots
                .claimed(&sandbox)
                .map(|(_, claimed)| (sandbox, claimed))
        })
        .filter(|(sandbox, claimed)| state_slot(topology, *sandbox, claimed))
        .count()
}

/// States a slot's facts to the plane; a slot whose hub is not found is logged, since its
/// admissions name no hub and their worker refuses them. Answers whether it was stated.
fn state_slot(topology: &SlotTopology, sandbox: SandboxId, claimed: &Claimed) -> bool {
    let stated = topology.slot_bound(sandbox, &claimed.tap, &claimed.generation);
    if !stated {
        tracing::warn!(%sandbox, tap = %claimed.tap, "a slot's hub was not found: its admissions name no hub");
    }
    stated
}

fn component(what: &str) -> impl FnOnce(BoxError) -> BoxError + '_ {
    move |error| BoxError::new(DaemonError::component(what, error))
}

impl NativeNetwork {
    /// Composes the native network over `host`: the recorded slots taken over (those of
    /// `standing_slots` where the earlier process was killed and recorded none), the hub and the
    /// policy table each sealed to them and to the bindings of `standing`, and `net`'s admissions
    /// routed to the egress workers' feeds under `run_dir`. A guest that outlived the earlier
    /// process keeps its network across the seals; one whose slot no run holds again, or whose
    /// policy resolves to nothing yet, stays denied until its admission is told again. Nothing
    /// runs until [`NativeNetwork::start`].
    pub fn compose(
        host: NativeHost,
        net: Arc<NetPlane>,
        topology: Arc<SlotTopology>,
        policies: Arc<dyn PolicySource>,
        standing: &[StandingBinding],
        standing_slots: &[StandingSlot],
        run_dir: &Path,
    ) -> Result<Arc<NativeNetwork>> {
        let NativeHost { settings, kernel } = host;
        let guest = settings.native_guest()?;
        let tables = HubTables::new(settings.hub.clone());
        let ipam = Ipam::new(&settings.ipam).map_err(|error| {
            DaemonError::component("hold the transit pools", BoxError::new(error))
        })?;
        let refill_workers = settings.slots.stock.refill_workers;
        let slots = Arc::new(
            SlotBook::new(
                settings.names.clone(),
                tables.clone(),
                Arc::clone(&kernel),
                ipam,
                settings.slots.clone(),
            )
            .map_err(|error| DaemonError::component("build the slot stock", error))?,
        );
        let taken = slots.take_over(standing_slots);
        tracing::info!(
            stocked = taken.stocked,
            held = taken.held,
            doomed = taken.doomed,
            refused = taken.refused,
            strays = taken.strays,
            "the slots an earlier process left are taken over"
        );
        let live = live_bindings(&slots, &*policies, standing);
        let marks: Vec<_> = live
            .iter()
            .map(|run| LiveBinding {
                generation: run.bound.generation.mark(),
                inspected: run.inspected,
                new_flows_per_sec: run.new_flows_per_sec,
            })
            .collect();
        kernel
            .hub(&tables.seal(&taken.elements, &marks), "the hub's seal")
            .map_err(|error| DaemonError::component("seal the hub", error))?;
        let mut policy = PolicyTable::new(settings.policy.clone());
        let bindings: Vec<Binding> = live.iter().map(|run| run.binding.clone()).collect();
        kernel
            .root(&policy.seal(&bindings), "the policy table's seal")
            .map_err(|error| DaemonError::component("seal the policy table", error))?;
        purge_stale(&slots, &*kernel)?;
        if !standing.is_empty() {
            tracing::info!(
                bound = live.len(),
                standing = standing.len(),
                "the seals hold the bindings of the runs an earlier process left"
            );
        }
        let bound = live.into_iter().map(|run| (run.sandbox, run.bound));
        let confirmed = Arc::downgrade(&slots);
        let hub_kernel = Arc::clone(&kernel);
        let feeds = EgressFeeds::new(
            run_dir,
            Arc::clone(&net),
            Arc::new(move || hub_kernel.hub_namespace()),
            Arc::clone(&policies),
            Arc::new(move |key| {
                if let Some(slots) = confirmed.upgrade() {
                    slots.retired(key);
                }
            }),
        );
        let counting = Arc::clone(&kernel);
        feeds.count_with(Arc::new(move |tap: &str| {
            let name = agentrun_net::IfName::new(tap).ok()?;
            counting
                .tap_counters(&name)
                .inspect_err(|error| tracing::debug!(tap, %error, "a TAP's counters were not read"))
                .ok()
                .map(Into::into)
        }));
        net.route_admissions(Arc::clone(&feeds) as _);
        let stated = state_held_slots(&slots, &topology);
        if stated > 0 {
            tracing::info!(
                stated,
                "the slots the runs hold again are stated to the plane"
            );
        }
        let (releases, released) = mpsc::channel();
        Ok(Arc::new(NativeNetwork {
            names: settings.names,
            marks: settings.marks,
            net,
            topology,
            kernel,
            tables,
            policy: Mutex::new(policy),
            policies,
            slots,
            feeds,
            bound: Mutex::new(bound.collect()),
            releases: Mutex::new(Some(releases)),
            released: Mutex::new(Some(released)),
            stopping: Arc::new(AtomicBool::new(false)),
            threads: Mutex::new(Vec::new()),
            refill_workers,
            guest,
            flows: flows::FlowWatch::default(),
        }))
    }

    /// The slot stock.
    pub fn slots(&self) -> &Arc<SlotBook> {
        &self.slots
    }

    /// The egress workers' feeds.
    pub fn feeds(&self) -> &Arc<EgressFeeds> {
        &self.feeds
    }

    /// Places executions through `supervisor` from now on.
    pub fn attach_supervisor(&self, supervisor: Arc<EgressSupervisor>) {
        self.feeds.attach(supervisor);
    }

    /// Starts the refill workers, the sweep and the maintenance pass.
    pub fn start(self: &Arc<Self>) -> Result<()> {
        let mut threads = self.threads.lock();
        let spawn = |name: &str, body: Box<dyn FnOnce() + Send>| {
            std::thread::Builder::new()
                .name(name.to_owned())
                .spawn(body)
                .map_err(|error| {
                    DaemonError::io("start a thread of the native network", name, error)
                })
        };
        for _ in 0..self.refill_workers.max(1) {
            let slots = Arc::clone(&self.slots);
            let stopping = Arc::clone(&self.stopping);
            threads.push(spawn(
                "slot-refill",
                Box::new(move || {
                    while !stopping.load(Ordering::Acquire) {
                        let wait = slots.work_once();
                        if !wait.is_zero() {
                            std::thread::sleep(wait.min(WORKER_NAP));
                        }
                    }
                }),
            )?);
        }
        let network = Arc::clone(self);
        threads.push(spawn(
            "slot-sweep",
            Box::new(move || {
                while !network.stopping.load(Ordering::Acquire) {
                    network.sweep_once();
                    std::thread::sleep(agentrun_net::SWEEP_RETRY.min(Duration::from_millis(250)));
                }
            }),
        )?);
        if let Some(released) = self.released.lock().take() {
            let released = Arc::new(Mutex::new(released));
            for _ in 0..RELEASE_WORKERS {
                let network = Arc::clone(self);
                let released = Arc::clone(&released);
                threads.push(spawn(
                    "slot-release",
                    Box::new(move || network.release_loop(&released)),
                )?);
            }
        }
        let network = Arc::clone(self);
        threads.push(spawn(
            "native-maintain",
            Box::new(move || network.maintain_loop()),
        )?);
        Ok(())
    }

    /// Releases the slots of ended runs, beside its like: the passes of the maintenance never
    /// wait for one.
    fn release_loop(&self, released: &Mutex<mpsc::Receiver<EndedRun>>) {
        while !self.stopping.load(Ordering::Acquire) {
            // One of them waits at the queue, and the rest for their turn to.
            let next = released.lock().recv_timeout(WORKER_NAP);
            match next {
                Ok(EndedRun { sandbox, run }) => {
                    self.release_slot(sandbox, run);
                    agentrun_net::NET_METRICS.slot_release(false);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn maintain_loop(self: Arc<Self>) {
        let mut next_pass = Instant::now();
        let mut next_orphans = Instant::now() + ORPHANS_EVERY;
        let mut next_look = Instant::now();
        while !self.stopping.load(Ordering::Acquire) {
            let wait = next_pass
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(250));
            std::thread::sleep(wait);
            let now = Instant::now();
            if now >= next_pass {
                self.feeds.maintain();
                self.slots.observe();
                next_pass = now + MAINTAIN_EVERY;
            }
            if now >= next_look {
                self.flows.look(&self.kernel, &self.slots);
                next_look = now + flows::LOOK_EVERY;
            }
            if now >= next_orphans {
                self.release_orphans();
                next_orphans = now + ORPHANS_EVERY;
            }
        }
    }

    /// One sweep step: a pass over the retired generations where one is due, then one over what
    /// was set apart where that is. Answers whether a pass ran and whether all of it is given
    /// out again.
    pub fn sweep_once(&self) -> Option<bool> {
        let retired = self
            .slots
            .sweep_due()
            .filter(|generations| !generations.is_empty())
            .map(|generations| self.sweep_retired(generations));
        let apart = self.slots.apart_pass().map(|pass| self.sweep_apart(&pass));
        match (retired, apart) {
            (None, None) => None,
            (retired, apart) => Some(retired.unwrap_or(true) && apart.unwrap_or(true)),
        }
    }

    /// A pass over `generations`: an object the kernel does not delete keeps its own generation
    /// alone. Where nothing goes through, the host failed and no generation did.
    fn sweep_retired(&self, generations: Vec<SlotGeneration>) -> bool {
        let pass = SweepPass::new(generations);
        let ended = match self.kernel.sweep(&pass) {
            Ok(refused) => {
                let named = named(&refused);
                let (alone, clear): (Vec<_>, Vec<_>) = pass
                    .generations()
                    .iter()
                    .copied()
                    .partition(|generation| generation.remnants().any(|r| named.contains(&r)));
                let mut ended = self.retire_all(&clear);
                if ended.done.is_empty() {
                    ended.again.extend(alone);
                } else {
                    ended.alone.extend(alone);
                }
                if !refused.is_empty() {
                    tracing::warn!(
                        objects = refused.len(),
                        first = ?refused[0],
                        "the kernel did not delete all that retired slots left"
                    );
                }
                ended
            }
            Err(error) => {
                tracing::warn!(%error, "a sweep pass failed: its generations wait for the next");
                Halved {
                    done: Vec::new(),
                    alone: Vec::new(),
                    again: pass.generations().to_vec(),
                }
            }
        };
        if !ended.alone.is_empty() {
            tracing::warn!(
                zones = ?ended.alone.iter().map(|g| g.zone.get()).collect::<Vec<_>>(),
                "generations are set apart: their addresses are not given out until a later sweep removes what they left"
            );
        }
        self.slots.pass_ended(&ended);
        ended.alone.is_empty() && ended.again.is_empty()
    }

    /// The pass over everything set apart: what goes through is given out again.
    fn sweep_apart(&self, pass: &SweepPass) -> bool {
        let kept = match self.kernel.sweep(pass) {
            Ok(refused) => {
                let mut kept = named(&refused);
                let clear: Vec<SlotGeneration> = pass
                    .generations()
                    .iter()
                    .copied()
                    .filter(|generation| !generation.remnants().any(|r| kept.contains(&r)))
                    .collect();
                let ended = self.retire_all(&clear);
                kept.extend(
                    ended
                        .alone
                        .iter()
                        .chain(&ended.again)
                        .map(|generation| Remnant::Zone(generation.zone.get())),
                );
                kept
            }
            Err(error) => {
                tracing::warn!(%error, "the sweep of what is set apart failed");
                pass.remnants().collect()
            }
        };
        let freed = self.slots.apart_ended(&kept);
        if freed > 0 {
            tracing::info!(freed, "what was set apart is given out again");
        }
        kept.is_empty()
    }

    /// Whatever a failed step left of the generations' elements, in the hub and in the policy
    /// table, `PURGE_BATCH` generations a transaction: a pass of thousands in one batch outgrows
    /// the netlink socket's buffer and fails whole, every pass after it larger still.
    fn retire_all(&self, generations: &[SlotGeneration]) -> Halved<SlotGeneration> {
        in_halves(
            generations,
            agentrun_net::PURGE_BATCH,
            ELEMENT_FAILURES,
            |part| self.retire_elements(part),
        )
    }

    /// Removes what `generations` left in the hub and in the policy table, in one transaction
    /// each. Answers whether both were removed.
    fn retire_elements(&self, generations: &[SlotGeneration]) -> bool {
        let mut removed = true;
        let mut hub = Transaction::new();
        for generation in generations {
            hub.append(self.tables.retire(generation));
        }
        if let Err(error) = self.kernel.hub(&hub, "a sweep's hub elements") {
            tracing::warn!(%error, generations = generations.len(), "a sweep's hub elements were not removed");
            removed = false;
        }
        let purges = self.policy.lock().purge(generations);
        for purge in purges {
            if let Err(error) = self.kernel.root(&purge, "a sweep's policy elements") {
                tracing::warn!(%error, generations = generations.len(), "a sweep's policy elements were not removed");
                removed = false;
            }
        }
        removed
    }

    /// The source of the slots the driver's jailed pooled processes are born holding.
    pub fn slot_source(&self) -> Arc<dyn agentrun_vmm_driver::SlotSource> {
        Arc::new(PooledSlots(Arc::clone(&self.slots)))
    }

    /// Stops the threads and records every slot the process holds for the next one.
    pub fn stop(&self) {
        self.stopping.store(true, Ordering::Release);
        self.releases.lock().take();
        self.slots.wake();
        let threads: Vec<JoinHandle<()>> = self.threads.lock().drain(..).collect();
        for thread in threads {
            let _ = thread.join();
        }
        match self.slots.record() {
            Ok(recorded) => {
                tracing::info!(recorded, "the slot stock is recorded for the next process")
            }
            Err(error) => tracing::warn!(%error, "the slot stock was not recorded"),
        }
    }

    /// Gives run `run` of `sandbox` its slot: its facts go to the plane once the slot is new to
    /// the run, and its policy is bound where it is not yet.
    fn claim_and_bind(
        &self,
        sandbox: SandboxId,
        run: u64,
        digest: Option<&str>,
        deadline: Instant,
    ) -> std::result::Result<Claimed, BoxError> {
        let known = self.slots.claimed(&sandbox);
        let claimed = self.slots.claim(sandbox, run, deadline)?;
        if known.as_ref().map(|(held_run, held)| (*held_run, held)) != Some((run, &claimed)) {
            state_slot(&self.topology, sandbox, &claimed);
        }
        if let Some(digest) = digest {
            self.bind(sandbox, run, &claimed, digest)?;
        }
        Ok(claimed)
    }

    /// Binds the run's slot generation to `digest` in the policy table and the hub's
    /// interception set. A digest no source resolves, or a kernel that refuses the binding,
    /// fails the bind and leaves the slot denied.
    fn bind(
        &self,
        sandbox: SandboxId,
        run: u64,
        claimed: &Claimed,
        digest: &str,
    ) -> std::result::Result<(), BoxError> {
        let wanted = Bound {
            run,
            generation: claimed.generation,
            digest: digest.to_owned(),
        };
        if self.bound.lock().get(&sandbox) == Some(&wanted) {
            return Ok(());
        }
        self.unbind(sandbox, run);
        let Some(policy) = self.policies.resolve(digest) else {
            return Err(BoxError::new(DaemonError::refused(format!(
                "no content resolves the policy {digest}: the slot stays denied"
            ))));
        };
        let binding = policy.binding(claimed.generation);
        let mut table = self.policy.lock();
        let plan = table.plan_bind(&binding);
        let applied = match &plan.elements {
            Some(elements) => self
                .kernel
                .root(elements, "a binding's elements")
                .or_else(|_| self.kernel.root(&plan.full, "a binding")),
            None => self.kernel.root(&plan.full, "a binding"),
        };
        if let Err(error) = applied {
            return Err(component("bind a policy: the slot stays denied")(error));
        }
        table.bound(&binding);
        drop(table);
        // Recorded before the interception, so a refused interception's unbind releases the
        // policy table's elements too.
        self.bound.lock().insert(sandbox, wanted);
        if let Err(error) = self.kernel.hub(
            &self
                .tables
                .bind(claimed.generation.mark(), policy.inspected),
            "a binding's interception",
        ) {
            self.unbind(sandbox, run);
            return Err(component("intercept a binding")(error));
        }
        Ok(())
    }

    /// Removes the binding of run `run` of `sandbox`, or of an earlier one: its elements in the
    /// policy table, then its interception. A later run's binding stands.
    fn unbind(&self, sandbox: SandboxId, run: u64) {
        let bound = {
            let mut bound = self.bound.lock();
            if bound.get(&sandbox).is_none_or(|held| held.run > run) {
                return;
            }
            bound.remove(&sandbox)
        };
        let Some(bound) = bound else {
            return;
        };
        let (elements, deletions) = self.policy.lock().unbind(&bound.generation);
        if let Err(error) = self.kernel.root(&elements, "a binding's release") {
            tracing::warn!(%sandbox, %error, "a binding's elements were not removed: the sweep removes them");
        }
        for deletion in deletions {
            // The kernel refuses a chain an element still jumps to.
            let _ = self.kernel.root(&deletion, "an idle digest's chains");
        }
        if let Err(error) = self.kernel.hub(
            &self.tables.unbind(bound.generation.mark()),
            "a binding's interception release",
        ) {
            tracing::warn!(%sandbox, %error, "a binding's interception was not removed");
        }
    }

    /// Releases the slot of run `run` of `sandbox`, whose VMM exited: its binding goes, and the
    /// slot goes back to the stock. A release that comes after the sandbox's next run took a
    /// slot changes nothing of that run.
    fn release_slot(&self, sandbox: SandboxId, run: u64) {
        self.unbind(sandbox, run);
        if self.slots.release(&sandbox, run).is_some() {
            tracing::debug!(%sandbox, run, "a run's slot went back to the stock");
        }
    }

    /// Whether a row now in `state` (none: removed) gives its run's slot back. A run whose VM is
    /// held keeps its slot while its row is paused, until the hold ends.
    fn gives_back(&self, sandbox: &SandboxId, state: Option<NodeState>) -> bool {
        match state {
            None | Some(NodeState::Ended) => true,
            Some(NodeState::Paused | NodeState::Archiving) => !self.slots.keeps(sandbox),
            Some(_) => false,
        }
    }

    /// Releases the slots of runs whose sandbox the plane no longer routes (a row that ended
    /// or went while nothing watched, a slot taken over for a run that did not come back). A
    /// held VM's row is paused, so not routed: its run keeps its slot.
    pub fn release_orphans(&self) -> usize {
        let orphans: Vec<(SandboxId, u64)> = self
            .slots
            .holders()
            .into_iter()
            .filter(|(sandbox, _)| self.net.route(sandbox).is_none() && !self.slots.keeps(sandbox))
            .collect();
        for (sandbox, run) in &orphans {
            self.release_slot(*sandbox, *run);
        }
        orphans.len()
    }

    /// Opens an admission's gates: the hub's (its mark in `open`, its generation's in
    /// `guest_open`, with the guest's own rate of new flows), then the host's.
    fn open_gates(
        &self,
        admission: &EgressAdmission,
        generation: SlotGeneration,
    ) -> std::result::Result<(), BoxError> {
        let mark = AdmissionMark::new(self.marks, admission.mark).map_err(BoxError::new)?;
        let rate = admission.flows.and_then(|flows| flows.new_per_sec());
        let hub = self.tables.open(mark, generation.mark(), rate);
        self.gates(mark, &hub, true)
    }

    /// Closes an admission's gates, the hub's first.
    fn close_gates(
        &self,
        mark: u32,
        generation: SlotGeneration,
    ) -> std::result::Result<(), BoxError> {
        let mark = AdmissionMark::new(self.marks, mark).map_err(BoxError::new)?;
        let hub = self.tables.close(mark, generation.mark());
        self.gates(mark, &hub, false)
    }

    fn gates(
        &self,
        mark: AdmissionMark,
        hub: &Transaction,
        open: bool,
    ) -> std::result::Result<(), BoxError> {
        let guest = self.kernel.hub(hub, "an admission's hub gates");
        // A close cuts the host's gate whatever the hub answered: either stops the guest's
        // traffic to the outside. The hub's goes first, so that the guest is silent before its
        // connections end.
        if open && guest.is_err() {
            return guest;
        }
        let host = self.kernel.root(
            &host_gate(&self.names, mark, open),
            "an admission's host gate",
        );
        guest.and(host)
    }
}

/// An admission's identity as the network channel names it.
fn identity_of(admission: &EgressAdmission) -> wire::AdmissionIdentity {
    wire::AdmissionIdentity {
        network_epoch: format!("e{}", admission.epoch),
        sandbox_id: admission.sandbox.to_string(),
        generation: admission.generation,
        admission: admission.admission,
        mark: admission.mark,
        policy_digest: admission.policy_digest.clone(),
    }
}

fn refusal(what: impl Into<String>) -> BoxError {
    BoxError::new(DaemonError::refused(what.into()))
}

impl NativeNetwork {
    /// The kernel evidence of `transfer` at `phase`, for its `admission` under `digest`.
    fn evidence(
        &self,
        transfer: &PolicyTransfer,
        admission: &EgressAdmission,
        revision: u64,
        digest: PolicyDigest,
        phase: agentrun_net::EvidencePhase,
    ) -> std::result::Result<agentrun_net::Evidence, BoxError> {
        Ok(agentrun_net::Evidence {
            fence: transfer.fence,
            operation: transfer.operation,
            revision,
            mark: AdmissionMark::new(self.marks, admission.mark).map_err(BoxError::new)?,
            phase,
            digest,
        })
    }

    /// The effective digest an admission's digest names: its binding's, else the digest itself.
    fn effective(&self, digest: &str) -> std::result::Result<PolicyDigest, BoxError> {
        match self.policies.resolve(digest) {
            Some(policy) => Ok(policy.effective),
            None => PolicyDigest::parse(digest)
                .map_err(|error| refusal(format!("the policy digest {digest}: {error}"))),
        }
    }

    /// The evidence the kernel holds of `generation`, read back.
    fn read_back(
        &self,
        generation: SlotGeneration,
    ) -> std::result::Result<Option<agentrun_net::Evidence>, BoxError> {
        let table = self.policy.lock().table().clone();
        agentrun_net::read_evidence(generation.mark(), self.marks, |set, key| {
            self.kernel.root_element(&table, set, key)
        })
    }

    /// One step of a live update of `sandbox`, whose slot generation is `generation`.
    fn update_step(
        &self,
        sandbox: SandboxId,
        run: u64,
        generation: SlotGeneration,
        transfer: &PolicyTransfer,
        step: PolicyStep,
    ) -> std::result::Result<(), BoxError> {
        use agentrun_net::EvidencePhase;
        let previous_mark =
            AdmissionMark::new(self.marks, transfer.previous.mark).map_err(BoxError::new)?;
        let next_mark =
            AdmissionMark::new(self.marks, transfer.next.mark).map_err(BoxError::new)?;
        let claim = agentrun_net::nft::model::TableRef::inet(self.names.claim_table());
        let worker = |phase| {
            // What was prepared is published or given up in a time of its own: the transfer's
            // may be over by then.
            let deadline = match phase {
                wire::PolicyTransferPhase::Prepare => transfer.deadline,
                _ => transfer.deadline.max(Instant::now() + SETTLING_WAIT),
            };
            self.feeds
                .transfer(
                    &identity_of(&transfer.previous),
                    &identity_of(&transfer.next),
                    phase,
                    &transfer.operation,
                    deadline,
                )
                .map_err(refusal)
        };
        match step {
            PolicyStep::Stage => {
                let policy = self
                    .policies
                    .resolve(&transfer.next.policy_digest)
                    .ok_or_else(|| refusal("no content resolves the update's policy"))?;
                let evidence = self.evidence(
                    transfer,
                    &transfer.next,
                    transfer.revision,
                    policy.effective,
                    EvidencePhase::Staged,
                )?;
                let stage = self.policy.lock().stage(
                    &policy.binding(generation),
                    transfer.serial,
                    &evidence,
                );
                self.kernel.root(&stage, "a live update's stage")
            }
            PolicyStep::Prepare => worker(wire::PolicyTransferPhase::Prepare),
            PolicyStep::Commit => {
                let policy = self
                    .policies
                    .resolve(&transfer.next.policy_digest)
                    .ok_or_else(|| refusal("no content resolves the update's policy"))?;
                let binding = policy.binding(generation);
                let evidence = self.evidence(
                    transfer,
                    &transfer.next,
                    transfer.revision,
                    policy.effective,
                    EvidencePhase::Committed,
                )?;
                self.kernel.hub(
                    &self.tables.transfer(previous_mark, next_mark),
                    "a live update's hub gate",
                )?;
                let commit =
                    self.policy
                        .lock()
                        .commit_update(&claim, &binding, previous_mark, &evidence);
                if let Err(error) = self.kernel.root(&commit, "a live update's commit") {
                    // A lost acknowledgement is never read as a rollback: the evidence decides.
                    match self.read_back(generation) {
                        Ok(Some(read)) if read == evidence => {
                            tracing::info!(%sandbox, %error, "a commit's answer was lost: its evidence proves it");
                        }
                        _ => return Err(error),
                    }
                }
                self.policy.lock().bound(&binding);
                self.bound.lock().insert(
                    sandbox,
                    Bound {
                        run,
                        generation,
                        digest: transfer.next.policy_digest.clone(),
                    },
                );
                // The interception follows the new profile: both elements go and the profile's
                // comes back, in one batch.
                let mut interception = self.tables.unbind(generation.mark());
                interception.append(self.tables.bind(generation.mark(), policy.inspected));
                if let Err(error) = self.kernel.hub(&interception, "an update's interception") {
                    tracing::warn!(%sandbox, %error, "an update's interception element was refused");
                }
                self.slots
                    .opened(&sandbox, (transfer.next.epoch, transfer.next.mark));
                self.net.transferred(
                    (transfer.previous.epoch, transfer.previous.mark),
                    &transfer.next,
                );
                Ok(())
            }
            PolicyStep::Publish => {
                worker(wire::PolicyTransferPhase::Publish)?;
                self.feeds.transferred(
                    (transfer.previous.epoch, transfer.previous.mark),
                    (transfer.next.epoch, transfer.next.mark),
                );
                Ok(())
            }
            PolicyStep::Settle => self.kernel.root(
                &self
                    .policy
                    .lock()
                    .drop_hold(generation.mark(), transfer.serial),
                "a live update's hold",
            ),
            PolicyStep::Abandon => {
                let closed = worker(wire::PolicyTransferPhase::Close);
                self.feeds
                    .abandoned((transfer.next.epoch, transfer.next.mark));
                if let Err(error) = closed {
                    tracing::info!(%sandbox, %error, "an abandoned transfer's close was not acknowledged: its worker is stated its admissions again");
                    self.feeds
                        .restate((transfer.previous.epoch, transfer.previous.mark));
                }
                // The hub gate goes back to the admission that stands where a commit moved it.
                let guest = self.kernel.hub(
                    &self.tables.transfer(next_mark, previous_mark),
                    "a live update's hub gate",
                );
                // And the replacement's mark is cut on the host whatever the hub answered.
                let digest = self.effective(&transfer.previous.policy_digest)?;
                let restored = self.evidence(
                    transfer,
                    &transfer.previous,
                    transfer.previous_revision,
                    digest,
                    EvidencePhase::Committed,
                )?;
                let abandon = self.policy.lock().abandon_update(
                    &claim,
                    generation.mark(),
                    next_mark,
                    transfer.serial,
                    &restored,
                );
                let host = self.kernel.root(&abandon, "a live update's abandon");
                guest.and(host)
            }
            PolicyStep::Close => {
                // Which of the two marks the hub passes is not known here, and the host's gate
                // alone stops both: it goes first. Each barrier is tried whatever became of the
                // one before it, and the first refusal is the answer.
                let marks = [previous_mark, next_mark];
                let evidence = self
                    .effective(&transfer.next.policy_digest)
                    .and_then(|digest| {
                        self.evidence(
                            transfer,
                            &transfer.next,
                            transfer.revision,
                            digest,
                            EvidencePhase::Closed,
                        )
                    });
                let host = match evidence {
                    Ok(closed) => {
                        let close = self.policy.lock().close_update(
                            &claim,
                            generation.mark(),
                            &marks,
                            transfer.serial,
                            &closed,
                        );
                        self.kernel.root(&close, "a live update's close")
                    }
                    Err(error) => Err(error),
                };
                if host.is_err() {
                    // Its evidence, or an element that is gone, may be what was refused.
                    for mark in marks {
                        let _ = self.kernel.root(
                            &host_gate(&self.names, mark, false),
                            "a closed admission's host gate",
                        );
                    }
                }
                let mut hub = self.tables.close(previous_mark, generation.mark());
                hub.append(self.tables.close(next_mark, generation.mark()));
                let guest = self.kernel.hub(&hub, "a live update's close");
                for admission in [&transfer.previous, &transfer.next] {
                    self.slots.retiring((admission.epoch, admission.mark));
                    if let Err(error) = self.net.retire(sandbox, admission.epoch, admission.mark) {
                        tracing::warn!(%sandbox, %error, "a closed transfer's retirement was not queued");
                    }
                }
                host.and(guest)
            }
        }
    }
}

/// The slot book as the driver's jailed partitions take from it.
#[derive(Debug)]
struct PooledSlots(Arc<SlotBook>);

impl agentrun_vmm_driver::SlotSource for PooledSlots {
    fn take_ready(&self) -> Option<agentrun_vmm_driver::PooledSlot> {
        self.0.take_for_pool()
    }

    fn returned(&self, token: u64) {
        self.0.pooled_returned(token);
    }
}

impl NetworkPlane for NativeNetwork {
    fn native_guest(&self) -> Option<NativeGuest> {
        Some(self.guest.clone())
    }

    fn retiring_admissions(&self, epoch: u64) -> usize {
        self.net
            .retiring()
            .iter()
            .filter(|(retiring, _)| *retiring == epoch)
            .count()
    }

    fn prove_epoch_retired(
        &self,
        range: MarkRange,
    ) -> std::result::Result<agentrun_net::EpochProof, BoxError> {
        if range != self.marks {
            return Err(BoxError::new(DaemonError::refused(format!(
                "the mark range {:#010x}/{:#010x} is not this network's",
                range.prefix(),
                range.mask()
            ))));
        }
        self.kernel.epoch_sockets(range)
    }

    fn transfers_policy(&self) -> bool {
        true
    }

    fn gateway(&self) -> Option<std::net::IpAddr> {
        Some(self.topology.gateway())
    }

    fn usage(
        &self,
        admission: &EgressAdmission,
        deadline: Instant,
    ) -> Option<agentrun_node::subsystems::NetworkTraffic> {
        let traffic = self
            .feeds
            .usage((admission.epoch, admission.mark), deadline)?;
        Some(agentrun_node::subsystems::NetworkTraffic {
            to_guest_bytes: traffic.to_guest_bytes,
            to_guest_packets: traffic.to_guest_packets,
            from_guest_bytes: traffic.from_guest_bytes,
            from_guest_packets: traffic.from_guest_packets,
            since_ms: traffic.since_ms,
        })
    }

    fn add_exports(
        &self,
        admission: &EgressAdmission,
        entries: &[agentrun_node::subsystems::ExportTableEntry],
        deadline: Instant,
    ) -> std::result::Result<(), String> {
        let wired = entries
            .iter()
            .map(|entry| {
                agentrun_node::subsystems::export_entry(entry)
                    .ok_or_else(|| format!("an export entry's digest `{}`", entry.digest))
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        // Restated with them from now on, before the worker is asked: a worker that took them
        // and whose answer was lost is stated them by the next connection, as is one that was
        // not connected.
        self.net
            .add_exports(admission.epoch, admission.mark, entries);
        self.feeds
            .add_exports((admission.epoch, admission.mark), wired, deadline)
    }

    fn policy_step(
        &self,
        sandbox: SandboxId,
        transfer: &PolicyTransfer,
        step: PolicyStep,
    ) -> std::result::Result<(), BoxError> {
        let (run, claimed) = self
            .slots
            .claimed(&sandbox)
            .ok_or_else(|| refusal("the run holds no network slot"))?;
        self.update_step(sandbox, run, claimed.generation, transfer, step)
    }

    fn policy_evidence(
        &self,
        sandbox: SandboxId,
    ) -> std::result::Result<Option<PolicyEvidence>, BoxError> {
        let Some((_, claimed)) = self.slots.claimed(&sandbox) else {
            return Ok(None);
        };
        Ok(self
            .read_back(claimed.generation)?
            .map(|evidence| PolicyEvidence {
                operation: evidence.operation,
                fence: evidence.fence,
                revision: evidence.revision,
                mark: evidence.mark.get(),
                phase: match evidence.phase {
                    agentrun_net::EvidencePhase::Staged => 's',
                    agentrun_net::EvidencePhase::Committed => 'a',
                    agentrun_net::EvidencePhase::Closed => 'c',
                },
                digest: evidence.digest.to_string(),
            }))
    }

    fn hand_over(&self, sandbox: SandboxId) -> std::result::Result<(), BoxError> {
        self.net.hand_over(sandbox)
    }

    fn close_egress(&self, sandbox: SandboxId) -> std::result::Result<(), BoxError> {
        self.net.close_egress(sandbox)
    }

    fn open_egress(&self, sandbox: SandboxId) -> std::result::Result<(), BoxError> {
        self.net.open_egress(sandbox)
    }

    fn release(&self, sandbox: SandboxId) -> std::result::Result<(), BoxError> {
        self.net.release(sandbox)?;
        // The engine ends the run it holds the sandbox for, so no later one has a slot.
        self.release_slot(sandbox, u64::MAX);
        Ok(())
    }

    fn hold_run(&self, sandbox: SandboxId) {
        self.slots.keep(&sandbox, true);
    }

    fn held_runs_on(&self, sandbox: SandboxId) {
        self.slots.keep(&sandbox, false);
    }

    fn held_ended(&self, sandbox: SandboxId) {
        if let Some(run) = self.slots.kept_run(&sandbox) {
            self.release_slot(sandbox, run);
        }
    }

    fn vmm_launched(&self, sandbox: SandboxId, generation: u64, backend: BackendId) {
        self.slots.vmm_launched(&sandbox, generation, backend);
    }

    fn vmm_exited(&self, sandbox: SandboxId, generation: u64, backend: BackendId) {
        self.slots.vmm_exited(&sandbox, generation, backend);
    }

    fn held_slot(&self, sandbox: SandboxId, generation: u64) -> Option<HeldSlot> {
        self.slots.held_slot(&sandbox, generation)
    }

    fn lost_slot(&self, sandbox: SandboxId, generation: u64) -> bool {
        self.slots.held_slot(&sandbox, generation).is_none()
    }

    fn take_back_queues(
        &self,
        sandbox: SandboxId,
        generation: u64,
        queues: Vec<std::os::fd::OwnedFd>,
    ) {
        // A VMM's copies of one queue are one queue: the first its slot keeps serves.
        for queue in queues {
            match self.slots.take_back(&sandbox, generation, queue) {
                Ok(true) => return,
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "a queue taken back from a VMM is not its slot's");
                }
            }
        }
    }

    fn assign(&self, admission: &EgressAdmission) -> std::result::Result<Option<Uuid>, String> {
        self.feeds
            .assign(
                (admission.epoch, admission.mark),
                ExecutionKey {
                    epoch: admission.epoch,
                    sandbox: admission.sandbox,
                    generation: admission.generation,
                },
            )
            .map(Some)
    }

    fn unassign(&self, admission: &EgressAdmission) {
        self.feeds.unassign((admission.epoch, admission.mark));
    }

    fn await_served(
        &self,
        admission: &EgressAdmission,
        deadline: Instant,
    ) -> std::result::Result<(), String> {
        self.feeds
            .await_served((admission.epoch, admission.mark), deadline)
    }

    fn start_began(&self) {
        self.slots.starts().began();
    }

    fn start_ended(&self) {
        self.slots.starts().ended();
    }

    fn take_pooled(&self, sandbox: SandboxId, generation: u64, token: u64) -> bool {
        match self.slots.take_pooled(sandbox, generation, token) {
            Some(claimed) => {
                state_slot(&self.topology, sandbox, &claimed);
                true
            }
            None => false,
        }
    }

    fn lend(
        &self,
        sandbox: SandboxId,
        generation: u64,
        queues: usize,
    ) -> std::result::Result<Option<LentNetwork>, BoxError> {
        if queues != 1 {
            return Err(BoxError::new(
                crate::error::UnsupportedSnafu {
                    what: format!("a NIC of {queues} queue pairs (a slot's TAP has one queue)"),
                }
                .build(),
            ));
        }
        self.claim_and_bind(sandbox, generation, None, Instant::now() + LEND_BOUND)?;
        let queue = self.slots.lend(&sandbox).ok_or_else(|| {
            BoxError::new(DaemonError::refused("the run's slot went meanwhile"))
        })??;
        let namespace = self.kernel.hub_namespace()?;
        let owner = |label: &str, kind, fd| {
            EndpointOwner::from_fd(label, kind, fd).map_err(|error| {
                BoxError::new(DaemonError::io("observe a lent endpoint", label, error))
            })
        };
        Ok(Some(LentNetwork {
            queues: vec![owner("tap-queue", EndpointKind::TapQueue, queue)?],
            namespace: owner("hub", EndpointKind::Namespace, namespace)?
                .at_path(self.topology.hub_path()),
        }))
    }

    fn bind(
        &self,
        sandbox: SandboxId,
        generation: u64,
        policy_digest: &str,
    ) -> std::result::Result<(), BoxError> {
        self.claim_and_bind(
            sandbox,
            generation,
            Some(policy_digest),
            Instant::now() + LEND_BOUND,
        )
        .map(|_| ())
        .map_err(component("bind a run with no admission"))
    }

    fn admit(&self, admission: &EgressAdmission) -> std::result::Result<(), BoxError> {
        let sandbox = admission.sandbox;
        let claimed = self
            .claim_and_bind(
                sandbox,
                admission.generation,
                Some(&admission.policy_digest),
                Instant::now() + LEND_BOUND,
            )
            .map_err(component("claim an admission's slot"))?;
        // Queued for its worker: only a start whose guest mounts through it waits for the answer.
        self.net.admit(admission)?;
        self.slots
            .opened(&sandbox, (admission.epoch, admission.mark));
        self.open_gates(admission, claimed.generation)
            .map_err(component("open an admission's gates"))
    }

    fn retire(
        &self,
        sandbox: SandboxId,
        epoch: u64,
        mark: u32,
    ) -> std::result::Result<(), BoxError> {
        let closed = match self.slots.claimed(&sandbox) {
            Some((_, claimed)) => self.close_gates(mark, claimed.generation),
            // A close whose elements are absent cuts nothing and still queues the `Retire`.
            None => Ok(()),
        };
        self.slots.retiring((epoch, mark));
        self.net.retire(sandbox, epoch, mark)?;
        closed.map_err(component("close an admission's gates"))
    }
}

impl RowObserver for NativeNetwork {
    fn committed(&self, change: &RowChange) {
        let state = change.after.as_ref().map(|after| after.state);
        // The later run the change names. A row that left with none before it was an ended one,
        // whose end gave the slot back.
        let run_of = |row: &Option<Arc<agentrun_node_store::SandboxEntry>>| {
            row.as_ref().map(|row| row.record.execution_generation.0)
        };
        if let Some(run) = run_of(&change.before).max(run_of(&change.after))
            && self.gives_back(&change.sandbox_id, state)
            && let Some(releases) = self.releases.lock().as_ref()
        {
            let sandbox = change.sandbox_id;
            if releases.send(EndedRun { sandbox, run }).is_ok() {
                agentrun_net::NET_METRICS.slot_release(true);
            }
        }
    }
}

/// How the control process answers the network process's resume asks: a traffic resume of
/// the paused run the request found, under the operation derived from it, so every request of
/// one pause joins one resume.
pub fn resume_answer<B: crate::backend::Backend>(
    engine: agentrun_node::Engine<B>,
) -> Arc<dyn Fn(&wire::Resume) -> wire::resumed::Outcome + Send + Sync> {
    Arc::new(move |ask: &wire::Resume| {
        let refused = |reason: String, retry_after_ms: Option<u64>| {
            wire::resumed::Outcome::Refused(wire::ResumeRefused {
                reason,
                retry_after_ms,
                explicit_resume_required: false,
            })
        };
        let Ok(sandbox) = SandboxId::parse(&ask.sandbox_id) else {
            return refused("the ask names no sandbox".to_owned(), None);
        };
        let Ok(bytes) = <[u8; 16]>::try_from(ask.paused_execution_id.as_slice()) else {
            return refused("the ask names no paused run".to_owned(), None);
        };
        let execution = ExecutionId::from_uuid(Uuid::from_bytes(bytes));
        let operation = OperationId::traffic_resume(sandbox, ask.paused_tenancy, execution);
        let mutation = agentrun_node::Mutation {
            operation_id: operation,
            digest: SemanticDigest::of_bytes(operation.uuid().as_bytes()),
            run: Some(execution),
        };
        match engine.resume(sandbox, mutation) {
            Ok(view) => wire::resumed::Outcome::Resumed(wire::ResumedTo {
                tenancy: view.entry().record.tenancy.0,
                execution_id: view
                    .execution_id()
                    .map(|execution| execution.uuid().as_bytes().to_vec())
                    .unwrap_or_default(),
            }),
            Err(error) => {
                use agentrun_error::ErrorExt as _;
                let retry = error
                    .retry_after()
                    .map(|after| u64::try_from(after.as_millis()).unwrap_or(u64::MAX));
                refused(error.to_string(), retry)
            }
        }
    })
}

/// The link to the network process: `<run_dir>/net/net.sock` dialled, and dialled again
/// whenever the connection ends or its process handed over to the next (100 ms doubling to 2 s
/// while it refuses); each connection
/// states everything first. Runs until `stop`.
pub fn spawn_link(
    plane: Arc<NetPlane>,
    socket: PathBuf,
    resume: Arc<dyn Fn(&wire::Resume) -> wire::resumed::Outcome + Send + Sync>,
    stop: tokio_util::sync::CancellationToken,
) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("net-link".to_owned())
        .spawn(move || {
            // From here a network process that does not beat within its grace degrades the
            // node's traffic.
            plane.watch_link();
            let mut backoff = Duration::from_millis(100);
            while !stop.is_cancelled() {
                let answer = Arc::clone(&resume);
                let connected = agentrun_node::subsystems::NetConnection::connect(
                    &socket,
                    &plane,
                    Box::new(move |ask| answer(ask)),
                );
                match connected {
                    Ok(connection) => {
                        tracing::info!("the network process's link is up");
                        backoff = Duration::from_millis(100);
                        while !connection.ended()
                            && !connection.handed_over()
                            && !stop.is_cancelled()
                        {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        // The connection of a process that handed over goes on beside the next,
                        // held by the plane.
                        if connection.handed_over() {
                            tracing::info!("the network process handed over: dialling the next");
                        } else if !stop.is_cancelled() {
                            tracing::info!("the network process's link ended: dialling again");
                        }
                    }
                    Err(error) => {
                        tracing::debug!(%error, "the network process does not answer yet");
                        std::thread::sleep(backoff);
                        backoff = (backoff * 2).min(Duration::from_secs(2));
                    }
                }
            }
        })
}

#[cfg(test)]
#[path = "native/testkit.test.rs"]
pub(crate) mod testkit;

#[cfg(test)]
#[path = "native.test.rs"]
mod tests;
