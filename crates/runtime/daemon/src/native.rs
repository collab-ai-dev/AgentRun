//! The node's native network, composed in the control process: the hub and the tables it
//! claims at start, the slot stock and its refill workers, each run's slot and the policy it is
//! bound to, the gates of each admission, the egress workers' feeds, the sweep of retired
//! generations and the link to the network process.
//!
//! - **Start** ([`NativeHost::claim`]): under the host's claim lock the node reads every claim
//!   table, refuses a range or account another node holds and a policy table whose node derives
//!   its tag, installs its claim table, makes or ensures the hub, and writes the policy table
//!   whole. That table holds nothing of a sandbox and is not written again.
//! - **Composition** ([`NativeNetwork::compose`]): the slots an earlier process recorded are
//!   taken over, the hub is sealed to them and to the bindings that stand (each admission the
//!   engine restates binds its run again), and the network plane's admissions are routed
//!   to the egress workers' feeds.
//! - **A start** is lent its slot's TAP queue ([`NetworkPlane::lend`]): the run claims a slot
//!   (ready, built under an inline permit, or waited for), its facts reach the plane, and its
//!   policy is bound. The admission's execution is placed in an egress worker group before
//!   anything records it open ([`NetworkPlane::assign`]); once it is recorded open the
//!   admission is queued on its group's feed and its gates open, the hub's then the host's.
//! - **A close** shuts the gates, the hub's then the host's, and queues the `Retire`; the slot
//!   goes back to the stock at the run's release (or when its row ends, is removed or pauses),
//!   ready once the worker confirmed the retirement. The release asks nothing of the kernel: what
//!   the hub still holds of the run goes with the slot's recycle or destruction.
//! - **Threads**: the refill workers, the sweep (a pass when it is due), and the maintenance pass
//!   that dials each group's feed again and releases the slots of runs that no longer have a row.

pub mod feed;
pub mod flows;
pub mod kernel;
pub mod slots;

use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_domain::FlowLimits;
use agentrun_error::BoxError;
use agentrun_identity::{BackendId, NodeId, SandboxId, Uuid};
use agentrun_net::nft::model::{TableRef, Transaction};
use agentrun_net::{
    AdmissionMark, Binding, FragmentLimits, GATEWAY_MAC, GUEST_MAC, GuestLink, Halved, HostNames,
    HubLimits, HubPlan, HubSettings, HubTables, Ipam, IpamSettings, LiveBinding, MarkRange,
    PolicyTable, PolicyTableSettings, Refusal, Retired, SlotGeneration, StockSettings, SweepPass,
    host_gate, in_halves, seal_host_gates,
};
use agentrun_network_policy::{
    CanonicalPolicy, Cidr, Composition, DirectRoutes, DirectSelector, DirectSelectors, PolicyDigest,
};
use agentrun_node::egress::{EgressSupervisor, ExecutionKey};
use agentrun_node::subsystems::{
    EgressAdmission, HeldSlot, HeldSlotState, LentNetwork, NET_GRACE, NativeGuest, NetPlane,
    NetworkPlane, NetworkState, PolicyEvidence, PolicyStep, PolicyTransfer,
};
use agentrun_node::{StandingBinding, StandingSlot};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_config::NodeConfiguration;
use agentrun_node_store::{NodeState, RowChange, RowObserver};
use agentrun_vmm_driver::{EndpointKind, EndpointOwner};
use ahash::{AHashMap, AHashSet};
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

/// The pauses after which a purge at start that failed is tried again, before the start is
/// refused.
const PURGE_AGAIN: [Duration; 2] = [Duration::from_millis(100), Duration::from_millis(500)];

/// The period of the maintenance pass.
pub const MAINTAIN_EVERY: Duration = Duration::from_secs(1);

/// How often the maintenance pass looks for slots of runs that have no row.
pub const ORPHANS_EVERY: Duration = Duration::from_secs(5);

/// How long a worker's acknowledgement is waited for at least once a live update is committed or
/// given up, whatever its caller's budget left: the other way out of a commit is a closed network.
const SETTLING_WAIT: Duration = Duration::from_secs(1);

/// A policy the node can enforce: the composition an admission's digest names, its effective
/// digest (which a live update's evidence names) and what its worker judges with.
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
    /// The documents the policy is composed of, each once.
    pub fn documents(&self) -> Vec<&Arc<CanonicalPolicy>> {
        let mut seen = AHashSet::new();
        let named = self.restrictions.iter().chain(self.grants.iter().flatten());
        named
            .filter(|policy| seen.insert(*policy.digest()))
            .collect()
    }

    /// What a generation is bound to under the policy: its interception, and of the node's
    /// `selectors` those it reaches past its worker. None where the profile inspects, or where the
    /// sandbox has a limit of its own for open flows (`own_limit`), which its worker counts.
    fn binding(&self, selectors: &DirectSelectors, own_limit: bool) -> Binding {
        let by_the_worker = self.inspected || own_limit || selectors.is_empty();
        let direct = match by_the_worker {
            true => DirectRoutes::default(),
            false => Composition::folded(self.restrictions.clone(), self.grants.clone())
                .inspect_err(|error| tracing::warn!(%error, "a policy composes nothing: its guest has no direct route"))
                .map(|composed| composed.direct_routes(selectors))
                .unwrap_or_default(),
        };
        Binding {
            inspected: self.inspected,
            direct,
        }
    }

    /// What composes the policy under `digest`, for a worker that has its documents.
    pub fn stated(&self, digest: &str) -> wire::PolicyBinding {
        let digests = |policies: &[Arc<CanonicalPolicy>]| {
            let digests = policies.iter().map(|policy| policy.digest().to_string());
            digests.collect()
        };
        wire::PolicyBinding {
            digest: digest.to_owned(),
            restrictions: digests(&self.restrictions),
            has_grants: self.grants.is_some(),
            grants: digests(self.grants.as_deref().unwrap_or_default()),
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
        let ipam = IpamSettings {
            ipv4_pool,
            ipv6_pool,
            max_network_slots: u32::try_from(configuration.admission.max_network_slots)
                .unwrap_or(u32::MAX),
            pooled_jails: configuration.pooled_slots(),
            reuse_delay: REUSE_DELAY,
        };
        let uplink = Ipam::new(&ipam)
            .map_err(|error| invalid("network.native", error))?
            .uplink();
        let plan = HubPlan {
            names: names.clone(),
            mtu: native.mtu,
            uplink,
            ipv4,
            ipv6,
            pools: pools.clone(),
            fragments: FragmentLimits::default(),
            solicited: configuration.guests_solicit(),
        };
        let network = &configuration.network;
        let deny = agentrun_net::deny_set_from_files(
            network.internal_allow_file.as_deref(),
            network.deny_always_file.as_deref(),
            &network.nat64,
        )
        .map_err(|error| invalid("network.deny_always_file", error))?;
        let trusted = |error| invalid("network.native.trusted_direct", error);
        // What the node is made of is nobody's service: its pools and its guests' links.
        let mut own = pools.clone();
        if ipv4.is_some() {
            own.push(cidr(
                "network.native.guest_ipv4_cidr",
                &native.guest_ipv4_cidr,
            )?);
        }
        if ipv6.is_some() {
            own.push(cidr(
                "network.native.guest_ipv6_cidr",
                &native.guest_ipv6_cidr,
            )?);
        }
        let selectors = native.direct_selectors().map_err(trusted)?;
        let direct = DirectSelectors::new(selectors, &deny, &own).map_err(trusted)?;
        let policy = PolicyTableSettings {
            names: names.clone(),
            pools: pools.clone(),
            deny: Arc::new(deny),
            marks,
            resolver: native.dns_resolver,
            direct: direct.clone(),
        };
        let hub = HubSettings {
            names: names.clone(),
            ipv4,
            ipv6,
            marks,
            limits: HubLimits {
                flows_per_second: native.hub.flows_per_second,
                flow_burst: native.hub.flow_burst,
                direct_flows: Some(native.workers.max_flows_per_sandbox),
                ..HubLimits::default()
            },
            direct,
            // Read of the host as the hub is made.
            node_addresses: Vec::new(),
        };
        let pool = &configuration.pool;
        let stock = StockSettings {
            low_watermark: pool.slot.low_watermark as usize,
            high_watermark: pool.slot.high_watermark as usize,
            refill_workers: pool.slot.refill_workers as usize,
            inline_builds: pool.slot.inline_builds as usize,
        };
        let slots = SlotSettings {
            tap: plan.tap(),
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
            net_uid: native
                .net_uid
                .ok_or_else(|| invalid("network.native.net_uid", "required"))?,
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
        let kept = |family: agentrun_vmm_driver::GuestFamily| agentrun_vmm_ir::NicAddress {
            address: family.address,
            prefix: family.prefix,
            gateway: family.gateway,
        };
        let link = agentrun_vmm_ir::NicLink {
            mtu: self.plan.mtu,
            gateway_mac: agentrun_vmm_ir::MacAddress::new(GATEWAY_MAC)
                .map_err(|error| invalid("network.native", error))?,
            ipv4: ipv4.map(kept),
            ipv6: ipv6.map(kept),
        };
        Ok(NativeGuest {
            nic: agentrun_vmm_ir::Nic {
                mac,
                queue_pairs: 1,
                link: Some(link),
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

/// The digest of what a slot's build depends on: the node's tag, the MTU, the guest links,
/// the transit pools and whether the guests solicit a router. A recorded slot of another digest is destroyed, not taken over.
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
    hasher.update([u8::from(plan.solicited)]);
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

    /// The node's check of a network's DNS servers: none inside its deny set, none an address the
    /// node holds.
    pub fn server_check(&self) -> agentrun_node::policies::ServerCheck {
        let denials = Arc::clone(&self.settings.policy.deny);
        agentrun_node::policies::ServerCheck(Arc::new(move |servers: &[std::net::SocketAddr]| {
            agentrun_egress::servers::check_servers(
                servers,
                &denials,
                agentrun_egress::sys::node_holds,
            )
            .map_err(|(server, refusal)| format!("{server}: {}", refusal.as_str()))
        }))
    }
}

#[cfg(not(target_os = "linux"))]
fn claim_on_host(_settings: NativeSettings) -> Result<NativeHost> {
    Err(crate::error::UnsupportedSnafu {
        what: "native networking",
    }
    .build())
}

/// The part of `settings` that the host decides: the node's own addresses, and whether it has direct
/// routes at all. Where the host's own rules end them, every flow goes by its worker: a flow that
/// was sent the direct way would end without a word.
#[cfg(target_os = "linux")]
fn on_this_host(mut settings: NativeSettings) -> Result<NativeSettings> {
    if settings.hub.direct.is_empty() {
        return Ok(settings);
    }
    settings.hub.node_addresses =
        agentrun_net::sys::addresses().map_err(boxed_net("read the host's addresses"))?;
    let blocked = blocked_direct(&settings.names, settings.hub.direct.as_slice());
    if !blocked.is_empty() {
        settings.hub.direct = DirectSelectors::default();
        settings.policy.direct = DirectSelectors::default();
        for line in &blocked {
            tracing::warn!(
                "network.native.trusted_direct serves nothing until the next start: {line}"
            );
        }
    }
    Ok(settings)
}

#[cfg(target_os = "linux")]
fn claim_on_host(settings: NativeSettings) -> Result<NativeHost> {
    use agentrun_net::{Claim, ClaimDecision, claim_install};

    let settings = on_this_host(settings)?;

    let dir = &settings.claim_directory;
    std::fs::create_dir_all(dir).map_err(|error| DaemonError::io("create", dir, error))?;
    let lock = claim_lock(&dir.join("startup.lock"), CLAIM_WAIT)?;
    let tables = agentrun_net::sys::host_tables().map_err(boxed_net("list the host's tables"))?;
    let names: Vec<&str> = tables.iter().map(|(name, _)| name.as_str()).collect();
    if let Some(table) = settings.names.tag_conflict(names.iter().copied()) {
        return Err(DaemonError::refused(format!(
            "the table {table} of another node derives this node's hub tag"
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
    // Before anything is made: guests that ran on keep their network, whatever the host's routes
    // became meanwhile.
    let recovered = decision == ClaimDecision::Recover;
    let beside = routes_beside(&settings, recovered)?;
    let tables = HubTables::new(settings.hub.clone());
    let kernel = kernel::LinuxHub::ensure(&settings.plan, &tables)
        .map_err(|error| DaemonError::component("make or ensure the hub", error))?;
    kernel
        .root(&claim_install(&settings.names, &claim), "the claim table")
        .map_err(|error| DaemonError::component("install the claim table", error))?;
    if !beside.stale.is_empty() {
        agentrun_net::sys::remove_routes(&beside.stale)
            .map_err(boxed_net("remove the routes of an earlier transit pool"))?;
        tracing::info!(
            routes = beside.stale.len(),
            "the routes of an earlier transit pool are removed"
        );
    }
    // The host's own setup does not wait for the claim lock: a route it added since shows now.
    routes_beside(&settings, recovered)?;
    drop(lock);
    tracing::info!(
        recovered,
        hub = %settings.names.hub(),
        "the node's marks are claimed and its hub is ensured"
    );
    NativeHost::over(settings, Arc::new(kernel))
}

/// The host's routes beside the node's transit pools. A route of another's that overlaps one
/// refuses the start; one that comes to a node whose guests may run is only named.
#[cfg(target_os = "linux")]
fn routes_beside(settings: &NativeSettings, recovered: bool) -> Result<agentrun_net::RoutesBeside> {
    let beside = agentrun_net::sys::routes_beside(&settings.plan)
        .map_err(boxed_net("read the host's routes"))?;
    if !beside.conflicts.is_empty() {
        let mut refusal = format!(
            "network.native: routes of this host overlap the transit pools ({}): give this node \
             another ipv4_cidr or ipv6_cidr",
            beside.conflicts.join(", ")
        );
        for hub in &beside.hubs {
            refusal.push_str(&format!(
                "; {hub} is the hub of another node, and `ip netns delete {hub}` removes it with \
                 its routes where that node is gone for good"
            ));
        }
        if !recovered {
            return Err(DaemonError::refused(refusal));
        }
        tracing::error!("{refusal}");
    }
    Ok(beside)
}

#[cfg(target_os = "linux")]
fn boxed_net(what: &'static str) -> impl FnOnce(agentrun_net::NetError) -> DaemonError {
    move |error| DaemonError::component(what, BoxError::new(error))
}

/// How long a start waits for the claim lock, which another node's start holds while it makes its
/// hub: a kernel whose links' lock is wanted by many takes long for that.
#[cfg(target_os = "linux")]
const CLAIM_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// The claim lock: held until it is dropped. A file that was removed while this start waited is
/// another lock by now, and the start waits for the new one.
#[cfg(target_os = "linux")]
fn claim_lock(path: &std::path::Path, wait: std::time::Duration) -> Result<std::fs::File> {
    use std::os::fd::AsFd as _;
    use std::os::unix::fs::MetadataExt as _;

    let began = std::time::Instant::now();
    let mut told = false;
    loop {
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)
            .map_err(|error| DaemonError::io("open the claim lock", path, error))?;
        match rustix::fs::flock(
            lock.as_fd(),
            rustix::fs::FlockOperation::NonBlockingLockExclusive,
        ) {
            Ok(()) => {
                let of = |file: std::fs::Metadata| (file.dev(), file.ino());
                let named = std::fs::metadata(path).ok().map(of);
                let held = lock
                    .metadata()
                    .map_err(|error| DaemonError::io("look at the claim lock", path, error))?;
                if named == Some(of(held)) {
                    return Ok(lock);
                }
            }
            Err(rustix::io::Errno::WOULDBLOCK) => {}
            Err(errno) => return Err(DaemonError::io("take the claim lock", path, errno.into())),
        }
        let waited = began.elapsed();
        if waited >= wait {
            return Err(DaemonError::refused(format!(
                "another node's start holds the claim lock {} for {} s and longer",
                path.display(),
                wait.as_secs()
            )));
        }
        if !told && waited >= std::time::Duration::from_secs(1) {
            told = true;
            tracing::warn!(lock = %path.display(), "waiting for the start of another node of this host");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// What of the host ends a guest's direct traffic to `selectors`, a line for each, for the node of
/// `names`: a packet passes every chain of the forward hook, not only the node's. None where the
/// node has no selector: its workers dial from the host itself.
#[cfg(target_os = "linux")]
pub fn blocked_direct(names: &HostNames, selectors: &[DirectSelector]) -> Vec<String> {
    use agentrun_network_policy::Family;

    if selectors.is_empty() {
        return Vec::new();
    }
    let of = |family| {
        let mut families = selectors.iter().map(|selector| selector.cidr().family());
        families.any(|its| its == family)
    };
    let off = [
        (Family::V4, "net.ipv4.ip_forward"),
        (Family::V6, "net.ipv6.conf.all.forwarding"),
    ];
    let off = off.into_iter().filter(|(family, key)| {
        let path = format!("/proc/sys/{}", key.replace('.', "/"));
        of(*family) && !std::fs::read_to_string(path).is_ok_and(|text| text.trim() == "1")
    });
    let mut lines: Vec<String> = off.map(|(_, key)| format!("{key} is not 1")).collect();
    let uplink = names.uplink_root();
    let chains = match agentrun_net::sys::dropping_chains(uplink.as_str()) {
        Ok(chains) => chains,
        Err(error) => {
            lines.push(format!("the host's forward chains were not read: {error}"));
            return lines;
        }
    };
    let line = |chain: &agentrun_net::DroppingChain| {
        format!(
            "{chain} drops what it does not know and no rule of its table names {uplink}: what a \
             guest sends past its worker ends there (beside Docker: iptables -I DOCKER-USER -i \
             {uplink} -j ACCEPT and iptables -I DOCKER-USER -o {uplink} -j ACCEPT, and ip6tables \
             the same)"
        )
    };
    lines.extend(chains.iter().map(line));
    lines
}

/// Off Linux nothing is forwarded.
#[cfg(not(target_os = "linux"))]
pub fn blocked_direct(_names: &HostNames, _selectors: &[DirectSelector]) -> Vec<String> {
    Vec::new()
}

/// The policy a run's slot is bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Bound {
    /// The run, by its generation.
    run: u64,
    generation: SlotGeneration,
    digest: String,
    /// Whether its worker counts its open flows by a limit of its own.
    own_limit: bool,
    /// What the hub holds of it.
    binding: Binding,
}

/// A run bound again at the start: what the seals write for it.
struct LiveRun {
    sandbox: SandboxId,
    /// Its admission's mark, whose gates stay open.
    mark: AdmissionMark,
    bound: Bound,
    new_flows_per_sec: Option<u32>,
}

/// The runs of `standing` whose slot is held again and whose policy resolves now.
fn live_bindings(
    slots: &SlotBook,
    marks: MarkRange,
    policies: &dyn PolicySource,
    selectors: &DirectSelectors,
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
        let mark = AdmissionMark::new(marks, run.mark)
            .inspect_err(|error| tracing::warn!(%sandbox, %error, "a live run's mark is not of the node's range: it stays denied until its admission is told again"))
            .ok()?;
        let own_limit = counts_open_flows(run.flows);
        Some(LiveRun {
            sandbox,
            mark,
            bound: Bound {
                run: run.generation,
                generation: claimed.generation,
                digest: digest.clone(),
                own_limit,
                binding: policy.binding(selectors, own_limit),
            },
            new_flows_per_sec: run.flows.and_then(|flows| flows.new_per_sec()),
        })
    });
    live.collect()
}

/// Whether the sandbox of `flows` has a limit of its own for the flows it holds open.
fn counts_open_flows(flows: Option<FlowLimits>) -> bool {
    flows.is_some_and(|flows| flows.open().is_some())
}

/// The zones of what the kernel refused to delete.
fn zones_of(refused: &[Refusal]) -> BTreeSet<u16> {
    refused.iter().map(|refusal| refusal.zone).collect()
}

/// The purge at start: the hub's listeners and the conntrack entries no slot taken over accounts
/// for go before a generation is given out, whose port and zone they would meet: a worker that
/// outlived the control process would serve the next guest of the port as the one before. What
/// the kernel does not delete holds back its zone alone. A purge that cannot tell what is left
/// is tried again a few times; then the start is refused, as where a table is not sealed.
fn purge_stale(slots: &SlotBook, kernel: &dyn HubKernel) -> Result<()> {
    let purge = slots.purge();
    let mut pauses = PURGE_AGAIN.iter();
    loop {
        match kernel.purge(&purge) {
            Ok(purged) => {
                tracing::info!(
                    entries = purged.deleted,
                    sockets = purged.sockets,
                    "the conntrack entries and the listeners no slot accounts for are purged"
                );
                if let Some(first) = purged.refused.first() {
                    let held_back = slots.hold_back(&purged.refused);
                    tracing::warn!(
                        entries = purged.refused.len(),
                        ?first,
                        held_back,
                        "the kernel did not delete all that no slot accounts for: the zones of the rest are not given out until a later sweep removes them"
                    );
                }
                return Ok(());
            }
            Err(error) => {
                let Some(pause) = pauses.next() else {
                    return Err(DaemonError::component(
                        "purge the stale conntrack entries",
                        error,
                    ));
                };
                tracing::warn!(%error, ?pause, "the purge at start failed: it is tried again");
                std::thread::sleep(*pause);
            }
        }
    }
}

/// The native network of the control process.
pub struct NativeNetwork {
    names: HostNames,
    /// The node's claim table: the open admissions, and the evidence of live updates.
    claim: TableRef,
    marks: MarkRange,
    net: Arc<NetPlane>,
    topology: Arc<SlotTopology>,
    kernel: Arc<dyn HubKernel>,
    /// The node's direct routes, as the hub has them.
    selectors: DirectSelectors,
    tables: HubTables,
    policies: Arc<dyn PolicySource>,
    slots: Arc<SlotBook>,
    feeds: Arc<EgressFeeds>,
    bound: Mutex<AHashMap<SandboxId, Bound>>,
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
    /// `standing_slots` where the earlier process was killed and recorded none), the hub sealed to
    /// them and to the bindings of `standing`, and `net`'s admissions routed to the egress
    /// workers' feeds under `run_dir`. A guest that outlived the earlier process keeps its
    /// network across the seal; one whose slot no run holds again, or whose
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
        let taken = slots.take_over(standing_slots).map_err(|error| {
            DaemonError::component("take over the slots an earlier process left", error)
        })?;
        tracing::info!(
            stocked = taken.stocked,
            held = taken.held,
            released = taken.released,
            doomed = taken.doomed,
            refused = taken.refused,
            strays = taken.strays,
            "the slots an earlier process left are taken over"
        );
        let live = live_bindings(
            &slots,
            settings.marks,
            &*policies,
            &settings.hub.direct,
            standing,
        );
        let marks: Vec<_> = live
            .iter()
            .map(|run| LiveBinding {
                admission: run.mark,
                generation: run.bound.generation.mark(),
                binding: run.bound.binding,
                new_flows_per_sec: run.new_flows_per_sec,
            })
            .collect();
        kernel
            .hub(&tables.seal(&taken.elements, &marks), "the hub's seal")
            .map_err(|error| DaemonError::component("seal the hub", error))?;
        // A run that ended while no control process ran left its marks open, and what still runs
        // for it goes out by them.
        let open: Vec<_> = live.iter().map(|run| run.mark).collect();
        kernel
            .root(
                &seal_host_gates(&settings.names, &open),
                "the host gates' seal",
            )
            .map_err(|error| DaemonError::component("seal the host gates", error))?;
        purge_stale(&slots, &*kernel)?;
        if !standing.is_empty() {
            tracing::info!(
                bound = live.len(),
                standing = standing.len(),
                "the seal holds the bindings of the runs an earlier process left"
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
        Ok(Arc::new(NativeNetwork {
            claim: TableRef::inet(settings.names.claim_table()),
            names: settings.names,
            marks: settings.marks,
            net,
            topology,
            kernel,
            selectors: settings.hub.direct,
            tables,
            policies,
            slots,
            feeds,
            bound: Mutex::new(bound.collect()),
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
            threads.push(spawn("slot-refill", Box::new(move || slots.work()))?);
        }
        let network = Arc::clone(self);
        threads.push(spawn(
            "slot-sweep",
            Box::new(move || {
                while network.slots.await_sweep() {
                    network.sweep_once();
                }
            }),
        )?);
        let network = Arc::clone(self);
        threads.push(spawn(
            "native-maintain",
            Box::new(move || network.maintain_loop()),
        )?);
        Ok(())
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
                agentrun_net::NET_METRICS.uplink(self.uplink_up());
                next_look = now + flows::LOOK_EVERY;
            }
            if now >= next_orphans {
                self.release_orphans();
                next_orphans = now + ORPHANS_EVERY;
            }
        }
    }

    /// Whether the root end of the uplink is there with a carrier: without one nothing of a guest
    /// leaves the node, while each guest looks well.
    fn uplink_up(&self) -> bool {
        let uplink = self.names.uplink_root();
        let carrier = format!("/sys/class/net/{uplink}/carrier");
        std::fs::read_to_string(carrier).is_ok_and(|carrier| carrier.trim() == "1")
    }

    /// One sweep step: a pass over the retired generations where one is due, then one over what
    /// was set apart where that is. Answers whether a pass ran and whether all of it is given
    /// out again.
    pub fn sweep_once(&self) -> Option<bool> {
        let retired = self
            .slots
            .sweep_due()
            .filter(|retired| !retired.is_empty())
            .map(|retired| self.sweep_retired(retired));
        let apart = self.slots.apart_pass().map(|pass| self.sweep_apart(&pass));
        match (retired, apart) {
            (None, None) => None,
            (retired, apart) => Some(retired.unwrap_or(true) && apart.unwrap_or(true)),
        }
    }

    /// A pass over the `retired` generations. What a failed step or a live update left of one
    /// goes first: an element that stands would let a late packet make what the pass deletes. An
    /// object the kernel does not delete keeps its own generation alone; where nothing goes
    /// through, the host failed and no generation did.
    fn sweep_retired(&self, retired: Vec<Retired>) -> bool {
        let begun = std::time::Instant::now();
        let as_retired = |generations: Vec<SlotGeneration>, dirty| {
            let retired = generations.into_iter();
            retired.map(move |generation| Retired { generation, dirty })
        };
        let (dirty, clean): (Vec<_>, Vec<_>) = retired.into_iter().partition(|r| r.dirty);
        let dirty: Vec<_> = dirty.iter().map(|retired| retired.generation).collect();
        let removed = self.retire_all(&dirty);
        let mut ended = Halved {
            done: Vec::new(),
            alone: as_retired(removed.alone, true).collect(),
            again: as_retired(removed.again, true).collect(),
        };
        let clean = clean.iter().map(|retired| retired.generation);
        let pass = SweepPass::new(clean.chain(removed.done).collect());
        let generations = pass.generations().to_vec();
        let refused = if pass.is_empty() {
            Ok(Vec::new())
        } else {
            self.kernel.sweep(&pass)
        };
        match refused {
            Ok(refused) => {
                let kept = zones_of(&refused);
                let (alone, done): (Vec<_>, Vec<_>) = generations
                    .into_iter()
                    .partition(|generation| kept.contains(&generation.zone.get()));
                ended.done.extend(as_retired(done, false));
                ended.alone.extend(as_retired(alone, false));
                if let Some(first) = refused.first() {
                    tracing::warn!(
                        objects = refused.len(),
                        ?first,
                        "the kernel did not delete all that retired slots left"
                    );
                }
            }
            Err(error) => {
                tracing::warn!(%error, "a sweep pass failed: its generations wait for the next");
                ended.again.extend(as_retired(generations, false));
            }
        }
        if ended.done.is_empty() {
            ended.again.append(&mut ended.alone);
        }
        if !ended.alone.is_empty() {
            tracing::warn!(
                zones = ?ended.alone.iter().map(|r| r.generation.zone.get()).collect::<Vec<_>>(),
                "generations are set apart: their addresses are not given out until a later sweep removes what they left"
            );
        }
        let took = begun.elapsed();
        self.slots.pass_ended(&ended, took);
        agentrun_net::NET_METRICS.swept(took);
        ended.alone.is_empty() && ended.again.is_empty()
    }

    /// The pass over everything set apart, in the same order: what goes through is given out
    /// again.
    fn sweep_apart(&self, pass: &SweepPass) -> bool {
        let removed = self.retire_all(pass.generations());
        let stands = removed.alone.iter().chain(&removed.again);
        let mut kept: BTreeSet<u16> = stands.map(|generation| generation.zone.get()).collect();
        match self.kernel.sweep(pass) {
            Ok(refused) => kept.extend(zones_of(&refused)),
            Err(error) => {
                tracing::warn!(%error, "the sweep of what is set apart failed");
                kept.extend(pass.zones());
            }
        }
        let freed = self.slots.apart_ended(&kept);
        if freed > 0 {
            tracing::info!(freed, "what was set apart is given out again");
        }
        kept.is_empty()
    }

    /// Whatever a failed step left of the generations' elements in the hub, and the evidence of
    /// their live updates, `PURGE_BATCH` generations a transaction: a pass of thousands in one
    /// batch outgrows the netlink socket's buffer and fails whole, every pass after it larger
    /// still.
    fn retire_all(&self, generations: &[SlotGeneration]) -> Halved<SlotGeneration> {
        in_halves(
            generations,
            agentrun_net::PURGE_BATCH,
            ELEMENT_FAILURES,
            |part| self.retire_elements(part),
        )
    }

    /// Removes what `generations` left in the hub and in the claim table, in one transaction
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
        let marks: Vec<_> = generations.iter().map(SlotGeneration::mark).collect();
        let forget = agentrun_net::forget_evidence(&self.claim, &marks);
        if let Err(error) = self.kernel.root(&forget, "a sweep's evidence") {
            tracing::warn!(%error, generations = generations.len(), "a sweep's evidence was not removed");
            removed = false;
        }
        removed
    }

    /// The source of the slots the driver's jailed pooled processes are born holding.
    pub fn slot_source(&self) -> Arc<dyn agentrun_vmm_driver::SlotSource> {
        Arc::new(PooledSlots(Arc::clone(&self.slots)))
    }

    /// Gives out no slot any more and ends the threads. The slots of pooled processes that end
    /// after this still come back for the record.
    pub fn close(&self) {
        self.stopping.store(true, Ordering::Release);
        self.slots.close();
        let threads: Vec<JoinHandle<()>> = self.threads.lock().drain(..).collect();
        for thread in threads {
            let _ = thread.join();
        }
    }

    /// Records every slot the closed network holds for the next process.
    pub fn record(&self) {
        match self.slots.record() {
            Ok(recorded) => {
                tracing::info!(recorded, "the slot stock is recorded for the next process")
            }
            Err(error) => tracing::warn!(%error, "the slot stock was not recorded"),
        }
    }

    /// Gives run `run` of `sandbox` its slot before its VM starts: its facts go to the plane once
    /// the slot is new to the run.
    fn claim(
        &self,
        sandbox: SandboxId,
        run: u64,
        until: Instant,
    ) -> std::result::Result<(), BoxError> {
        let known = self.slots.claimed(&sandbox);
        let until = until.min(Instant::now() + LEND_BOUND);
        let claimed = self.slots.claim(sandbox, run, until)?;
        if known.as_ref().map(|(held_run, held)| (*held_run, held)) != Some((run, &claimed)) {
            state_slot(&self.topology, sandbox, &claimed);
        }
        Ok(())
    }

    /// What binds the generation of the slot run `run` holds to `digest`, and the change of the
    /// hub that does it: what the guest sends goes to its worker, as the policy's profile says.
    /// None where the run is bound to it. A digest no source resolves leaves the slot denied.
    /// `own_limit` is whether the sandbox has a limit of its own for open flows; none keeps what the
    /// run was last said to have.
    fn binding_of(
        &self,
        sandbox: SandboxId,
        run: u64,
        generation: SlotGeneration,
        digest: &str,
        own_limit: Option<bool>,
    ) -> std::result::Result<Option<(Bound, Transaction)>, BoxError> {
        // The binding of an earlier run went, or goes, with that run's slot.
        let bound = self.bound_on(&sandbox, generation);
        let own_limit = own_limit.unwrap_or_else(|| {
            let held = bound.as_ref().filter(|bound| bound.run == run);
            held.is_some_and(|bound| bound.own_limit)
        });
        if bound.as_ref().is_some_and(|bound| {
            bound.run == run && bound.digest == digest && bound.own_limit == own_limit
        }) {
            return Ok(None);
        }
        let Some(policy) = self.policies.resolve(digest) else {
            return Err(BoxError::new(DaemonError::refused(format!(
                "no content resolves the policy {digest}: the slot stays denied"
            ))));
        };
        let mark = generation.mark();
        let binding = policy.binding(&self.selectors, own_limit);
        let interception = match bound {
            Some(bound) => self.tables.rebind(mark, bound.binding, binding),
            None => self.tables.bind(mark, binding),
        };
        let wanted = Bound {
            run,
            generation,
            digest: digest.to_owned(),
            own_limit,
            binding,
        };
        Ok(Some((wanted, interception)))
    }

    /// What the slot `generation` that `sandbox` holds is bound to.
    fn bound_on(&self, sandbox: &SandboxId, generation: SlotGeneration) -> Option<Bound> {
        let bound = self.bound.lock();
        bound
            .get(sandbox)
            .filter(|bound| bound.generation == generation)
            .cloned()
    }

    /// Releases the slot of run `run` of `sandbox`, whose VMM exited or is exiting: its binding is
    /// forgotten, and the slot goes back to the stock, whose next step on it removes what the hub
    /// holds of it. A release that comes after the sandbox's next run took a slot changes nothing
    /// of that run.
    fn release_slot(&self, sandbox: SandboxId, run: u64) {
        let mut bound = self.bound.lock();
        if bound.get(&sandbox).is_some_and(|bound| bound.run <= run) {
            bound.remove(&sandbox);
        }
        drop(bound);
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

    /// Opens an admission's gates: the host's, through which nothing comes yet, and then in one
    /// transaction of the hub the `interception` of a run that is not bound, its mark in `open`,
    /// and its generation's in `guest_open` with the guest's own rate of new flows. The guest's
    /// first packet finds all of it: a connection its worker dialled before the host's gate stood
    /// open would lose its first packet, and wait a second for the next.
    fn open_gates(
        &self,
        admission: &EgressAdmission,
        generation: SlotGeneration,
        interception: Transaction,
    ) -> std::result::Result<(), BoxError> {
        let mark = AdmissionMark::new(self.marks, admission.mark).map_err(BoxError::new)?;
        let rate = admission.flows.and_then(|flows| flows.new_per_sec());
        self.kernel.root(
            &host_gate(&self.names, mark, true),
            "an admission's host gate",
        )?;
        let mut hub = interception;
        hub.append(self.tables.open(mark, generation.mark(), rate));
        self.kernel.gate(&hub, "an admission's hub gates")
    }

    /// Closes an admission's gates, the hub's first, so that the guest is silent before its
    /// connections end: the slot's of `generation` with them, where the admission is on one. The
    /// host's is cut whatever the hub answered: either stops the guest's traffic to the outside.
    fn close_gates(
        &self,
        mark: u32,
        generation: Option<SlotGeneration>,
    ) -> std::result::Result<(), BoxError> {
        let mark = AdmissionMark::new(self.marks, mark).map_err(BoxError::new)?;
        let hub = match generation {
            Some(generation) => self.tables.close(mark, generation.mark()),
            None => self.tables.close_mark(mark),
        };
        let guest = self.kernel.gate(&hub, "an admission's hub gates");
        let host = self.kernel.root(
            &host_gate(&self.names, mark, false),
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
        agentrun_net::read_evidence(generation.mark(), self.marks, |set, key| {
            self.kernel.root_element(&self.claim, set, key)
        })
    }

    /// Records the permissions an update left to `generation` before its commit.
    fn narrowed(&self, sandbox: &SandboxId, generation: SlotGeneration, direct: DirectRoutes) {
        if let Some(bound) = self.bound.lock().get_mut(sandbox)
            && bound.generation == generation
        {
            bound.binding.direct = direct;
        }
    }

    /// What `generation` is bound to, and what it is bound to under the policy that stands once
    /// `transfer` is given up. None where nothing bound it or no content resolves that policy: the
    /// permissions of both policies are all it keeps then.
    fn standing_binding(
        &self,
        sandbox: &SandboxId,
        generation: SlotGeneration,
        transfer: &PolicyTransfer,
    ) -> Option<(Bound, Bound)> {
        let held = self.bound_on(sandbox, generation)?;
        let digest = &transfer.previous.policy_digest;
        let binding = self
            .policies
            .resolve(digest)?
            .binding(&self.selectors, held.own_limit);
        let standing = Bound {
            digest: digest.clone(),
            binding,
            ..held.clone()
        };
        Some((held, standing))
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
                // Nothing but the sweep removes the evidence once the slot is recycled.
                self.slots.mark_dirty(&sandbox);
                let stage = agentrun_net::write_evidence(&self.claim, generation.mark(), &evidence);
                self.kernel.root(&stage, "a live update's stage")
            }
            PolicyStep::Prepare => worker(wire::PolicyTransferPhase::Prepare),
            PolicyStep::Commit => {
                let policy = self
                    .policies
                    .resolve(&transfer.next.policy_digest)
                    .ok_or_else(|| refusal("no content resolves the update's policy"))?;
                let evidence = self.evidence(
                    transfer,
                    &transfer.next,
                    transfer.revision,
                    policy.effective,
                    EvidencePhase::Committed,
                )?;
                // No packet passes by a permission that either policy refuses: what the next one
                // gives beyond the previous waits for the commit.
                let held = self.bound_on(&sandbox, generation);
                let own_limit = held.as_ref().is_some_and(|bound| bound.own_limit);
                let next = policy.binding(&self.selectors, own_limit);
                let mut binding = held.map_or(
                    Binding {
                        inspected: !next.inspected,
                        direct: DirectRoutes::default(),
                    },
                    |bound| bound.binding,
                );
                binding.direct = binding.direct.common(&next.direct);
                let mut gate = self.tables.transfer(previous_mark, next_mark);
                gate.append(self.tables.permit(generation.mark(), &binding.direct));
                self.kernel.gate(&gate, "a live update's hub gate")?;
                self.narrowed(&sandbox, generation, binding.direct);
                let commit = agentrun_net::commit_update(
                    &self.claim,
                    generation.mark(),
                    previous_mark,
                    &evidence,
                );
                if let Err(error) = self.kernel.root(&commit, "a live update's commit") {
                    // A lost acknowledgement is never read as a rollback: the evidence decides.
                    match self.read_back(generation) {
                        Ok(Some(read)) if read == evidence => {
                            tracing::info!(%sandbox, %error, "a commit's answer was lost: its evidence proves it");
                        }
                        _ => return Err(error),
                    }
                }
                // The interception and the direct routes follow the new policy.
                let moved = self.tables.rebind(generation.mark(), binding, next);
                match self.kernel.gate(&moved, "an update's interception") {
                    Ok(()) => binding = next,
                    Err(error) => {
                        tracing::warn!(%sandbox, %error, "an update's interception element was refused");
                    }
                }
                self.bound.lock().insert(
                    sandbox,
                    Bound {
                        run,
                        generation,
                        digest: transfer.next.policy_digest.clone(),
                        own_limit,
                        binding,
                    },
                );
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
            PolicyStep::Abandon => {
                let closed = worker(wire::PolicyTransferPhase::Close);
                self.feeds
                    .abandoned((transfer.next.epoch, transfer.next.mark));
                if let Err(error) = closed {
                    tracing::info!(%sandbox, %error, "an abandoned transfer's close was not acknowledged: its worker is stated its admissions again");
                    self.feeds
                        .restate((transfer.previous.epoch, transfer.previous.mark));
                }
                // The hub gate goes back to the admission that stands where a commit moved it, and
                // with it what its policy gave.
                let mut gate = self.tables.transfer(next_mark, previous_mark);
                let standing = self.standing_binding(&sandbox, generation, transfer);
                if let Some((held, standing)) = &standing {
                    gate.append(self.tables.rebind(
                        generation.mark(),
                        held.binding,
                        standing.binding,
                    ));
                }
                let guest = self.kernel.gate(&gate, "a live update's hub gate");
                if let (Ok(()), Some((_, standing))) = (&guest, standing) {
                    self.bound.lock().insert(sandbox, standing);
                }
                // And the replacement's mark is cut on the host whatever the hub answered.
                let digest = self.effective(&transfer.previous.policy_digest)?;
                let restored = self.evidence(
                    transfer,
                    &transfer.previous,
                    transfer.previous_revision,
                    digest,
                    EvidencePhase::Committed,
                )?;
                let abandon = agentrun_net::close_update(
                    &self.claim,
                    generation.mark(),
                    &[next_mark],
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
                        let close = agentrun_net::close_update(
                            &self.claim,
                            generation.mark(),
                            &marks,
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
                let guest = self.kernel.gate(&hub, "a live update's close");
                for admission in [&transfer.previous, &transfer.next] {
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

    fn network_state(&self) -> Option<NetworkState> {
        Some(self.slots.state())
    }

    fn held_slots(&self, after: Option<SandboxId>, most: usize) -> Vec<HeldSlotState> {
        self.slots.held_page(after, most)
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

    fn hold_sessions(&self, sandbox: SandboxId) {
        self.net.hold_sessions(sandbox);
    }

    fn let_sessions(&self, sandbox: SandboxId) {
        self.net.let_sessions(sandbox);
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
        until: Instant,
    ) -> std::result::Result<Option<LentNetwork>, BoxError> {
        if queues != 1 {
            return Err(BoxError::new(
                crate::error::UnsupportedSnafu {
                    what: format!("a NIC of {queues} queue pairs (a slot's TAP has one queue)"),
                }
                .build(),
            ));
        }
        self.claim(sandbox, generation, until)?;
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
        let bind = || {
            let held = self.slots.held_claim(&sandbox, generation)?;
            // The admission that opens its gates brings the limits of its own.
            let held = held.generation;
            let binding = self.binding_of(sandbox, generation, held, policy_digest, None)?;
            if let Some((bound, interception)) = binding {
                self.kernel
                    .gate(&interception, "a binding's interception")?;
                self.bound.lock().insert(sandbox, bound);
            }
            Ok(())
        };
        bind().map_err(component("bind a run with no admission"))
    }

    fn admit(&self, admission: &EgressAdmission) -> std::result::Result<(), BoxError> {
        let (sandbox, run) = (admission.sandbox, admission.generation);
        let held = self
            .slots
            .held_claim(&sandbox, run)
            .map_err(component("find an admission's slot"))?;
        let binding = self
            .binding_of(
                sandbox,
                run,
                held.generation,
                &admission.policy_digest,
                Some(counts_open_flows(admission.flows)),
            )
            .map_err(component("bind an admission's slot"))?;
        // The slot waits for the admission's retirement from here: the worker may confirm it as
        // soon as the admission is queued.
        let key = (admission.epoch, admission.mark);
        self.slots.opened(&sandbox, key);
        // Queued for its worker: only a start whose guest mounts through it waits for the answer.
        self.net
            .admit(admission)
            .inspect_err(|_| self.slots.retired(key))?;
        let (bound, interception) = binding.unzip();
        self.open_gates(admission, held.generation, interception.unwrap_or_default())
            .map_err(component("open an admission's gates"))?;
        if let Some(bound) = bound {
            self.bound.lock().insert(sandbox, bound);
        }
        Ok(())
    }

    fn retire(
        &self,
        sandbox: SandboxId,
        epoch: u64,
        mark: u32,
    ) -> std::result::Result<(), BoxError> {
        let generation = self.slots.generation_of(&sandbox, (epoch, mark));
        // A refused cut still queues the `Retire`.
        let closed = self.close_gates(mark, generation);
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
        {
            self.release_slot(change.sandbox_id, run);
        }
    }
}

/// The link to the network process: `<run_dir>/net/net.sock` dialled, and dialled again
/// whenever the connection ends or its process handed over to the next; each connection states
/// everything first. The next dial waits 100 ms, doubling to 2 s while no connection served: a
/// process that accepts and refuses costs no more than one that is not there. `account` is the
/// network process's user, where the node knows it. Runs until `stop`.
pub fn spawn_link(
    plane: Arc<NetPlane>,
    socket: PathBuf,
    resume: agentrun_node::subsystems::ResumeAnswer,
    account: Option<u32>,
    stop: tokio_util::sync::CancellationToken,
) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("net-link".to_owned())
        .spawn(move || {
            // From here a network process that does not beat within its grace degrades the
            // node's traffic.
            plane.watch_link();
            let mut pause = FIRST_REDIAL;
            // What the last connection that did not serve was told: said once, and not each time.
            let mut told = None;
            while !stop.is_cancelled() {
                let connected = agentrun_node::subsystems::NetConnection::connect(
                    &socket,
                    &plane,
                    Arc::clone(&resume),
                    account,
                );
                match connected {
                    Ok(connection) => {
                        let since = Instant::now();
                        let mut up = false;
                        while !connection.ended()
                            && !connection.handed_over()
                            && !stop.is_cancelled()
                        {
                            std::thread::sleep(Duration::from_millis(50));
                            if !up && connection.served() {
                                up = true;
                                tracing::info!("the network process's link is up");
                            }
                            // An open connection on which no beat comes says nothing of itself: the
                            // next one finds the process, or that there is none.
                            let now = Instant::now();
                            if now.saturating_duration_since(since) >= NET_GRACE
                                && plane.unserved_at(now)
                            {
                                tracing::warn!("the network process is silent: its link is ended");
                                connection.end();
                            }
                        }
                        // The connection of a process that handed over goes on beside the next,
                        // held by the plane.
                        if connection.handed_over() {
                            tracing::info!("the network process handed over: dialling the next");
                            pause = FIRST_REDIAL;
                            continue;
                        }
                        if connection.served() {
                            tracing::info!("the network process's link ended: dialling again");
                            pause = FIRST_REDIAL;
                            told = None;
                            continue;
                        }
                        let refusal = connection.refusal();
                        if refusal.is_some() && refusal != told {
                            tracing::warn!(
                                reason = refusal.as_deref(),
                                "the network process refuses the connection: it is dialled again"
                            );
                            told = refusal;
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                        let refusal = Some(error.to_string());
                        if refusal != told {
                            tracing::error!(%error, "the network process's socket is not used");
                            told = refusal;
                        }
                    }
                    Err(error) => {
                        tracing::debug!(%error, "the network process does not answer yet");
                    }
                }
                std::thread::sleep(pause);
                pause = (pause * 2).min(LONGEST_REDIAL);
            }
        })
}

/// The pause before the network process is dialled again, at first and at most.
const FIRST_REDIAL: Duration = Duration::from_millis(100);
const LONGEST_REDIAL: Duration = Duration::from_secs(2);

#[cfg(test)]
#[path = "native/testkit.test.rs"]
pub(crate) mod testkit;

#[cfg(test)]
#[path = "native.test.rs"]
mod tests;
