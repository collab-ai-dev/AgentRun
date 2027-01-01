//! Candidate analysis: whether a node can take a create, whether it can take it now, and how
//! it ranks; the selector that keeps the best of each set; the sample walk; and what a create
//! does when it finds no candidate.
//!
//! A node is **statically feasible** when it is placeable and in the domain; it satisfies the
//! constraints; it has not refused this workload, a subject the create carries, or the shape as
//! infeasible; its catalog agrees with the create's meanings; and its allocatable holds the
//! request. A tried node, and a tripped node whose trial is out, count as feasible and are no
//! candidate. A feasible node is **immediate** when its free room less this replica's claims in
//! flight holds the request, it has no live capacity refusal of the shape, and each mount
//! provider has room for the start's mounts.

use std::collections::BTreeMap;
use std::sync::Arc;

use agentrun_identity::{ArtifactId, ContentDigest, NodeTag, OperationId, TenantId};

use crate::candidate::{
    AttemptSummary, Candidate, FNV_OFFSET, MemoryDistance, RANK_WHOLE_LIST_AT_MOST, RankKey,
    SELECTOR_KEEP, Score, Standing, TemplateDistance, Unplaced, fnv1a, mix64, stable_tie,
};
use crate::catalog::catalog_agrees;
use crate::fairness::PPM;
use crate::fault::{FaultBand, Gate};
use crate::node::{NodeKind, PressureLevel, VirtRequirement};
use crate::refusal::{NodeRevisions, RefusalMemory, RefusalQuery, ShapeDigest, WorkloadDigest};
use crate::resource::{ResourceMeaning, ResourceVector};
use crate::settings::PlacementSettings;
use crate::shared_map::SharedMap;
use crate::ticket::{MountDemand, PlacementConstraints};
use crate::value::{DomainId, NodeKey, UnixMs, WarmKeyText};

/// Past this utilization bucket of 64, template and memory distances count as the furthest, so
/// the nodes nearest a template do not take every create until full.
pub const LOCALITY_BUCKET_LIMIT: u64 = 48;

/// The flags of a template a node holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct HoldingFlags {
    /// Its head is ready.
    pub head: bool,
    /// The remote plane holds every object of it.
    pub encoded: bool,
    /// Every image has an entry in the realization index.
    pub realized: bool,
    /// Its hot entries are held.
    pub hot: bool,
    /// Its startup disk is laid out flat.
    pub flat_disk: bool,
    /// Its startup memory is decoded flat.
    pub flat_memory: bool,
}

impl HoldingFlags {
    /// How near the holding puts a create of the template.
    pub const fn distance(self) -> TemplateDistance {
        if self.realized {
            TemplateDistance::Realized
        } else if self.hot || (self.flat_disk && self.flat_memory) {
            TemplateDistance::Complete
        } else {
            TemplateDistance::Registered
        }
    }
}

/// One template a node holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holding {
    /// Its readiness.
    pub flags: HoldingFlags,
    /// What it adds to the digest of the node's holdings: the identity of its bytes is in it.
    pub hash: u64,
}

/// Warm stock of one tenant and key at a node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WarmStock {
    /// Idle stock ready to take.
    pub ready: u64,
    /// Stock being built.
    pub creating: u64,
    /// The age of the oldest ready stock.
    pub oldest_ready_age_secs: Option<u64>,
}

/// Whose warm stock, and under which key.
pub type StockKey = (TenantId, WarmKeyText);

/// A live-mount provider of a node.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MountProvider {
    /// The provider.
    pub name: String,
    /// The most mounts it holds.
    pub max_mounts: u32,
    /// Withdrawn while its process is down.
    pub withdrawn: bool,
}

/// A restore format a node reads.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RestoreFormat {
    /// The VMM family.
    pub family: String,
    /// The format revision.
    pub revision: u64,
}

impl RestoreFormat {
    /// Whether a node that reads this format restores a checkpoint `saved` in: the same family,
    /// at the same or an older revision.
    pub fn reads(&self, saved: &RestoreFormat) -> bool {
        self.family == saved.family && self.revision >= saved.revision
    }
}

/// A node's measured host memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HostMemory {
    /// Total, in MiB.
    pub total_mib: u64,
    /// Used, in MiB.
    pub used_mib: u64,
}

/// The busy share from which the CPUs of a host count as full, in sixty-fourths of its logical
/// CPUs, where two threads share a core: from about a third on, a running thread more and more
/// often finds the other thread of its core busy, and every guest slows, long before one waits
/// for a CPU. Every scheduler of a cell must agree on it, so it is no setting.
pub const CPU_LIMIT_SHARED: u32 = 22;

/// [`CPU_LIMIT_SHARED`] where a core runs one thread: two thirds.
pub const CPU_LIMIT_WHOLE: u32 = 43;

/// How busy a node's CPUs are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HostCpu {
    /// The share that ran something lately, in sixty-fourths.
    pub busy_64ths: u32,
    /// The threads of a core.
    pub threads_per_core: u32,
}

impl HostCpu {
    /// Whether one more guest slows those that run.
    pub fn is_past_limit(&self) -> bool {
        let limit = if self.threads_per_core > 1 {
            CPU_LIMIT_SHARED
        } else {
            CPU_LIMIT_WHOLE
        };
        self.busy_64ths >= limit
    }
}

/// How full the stocks are that a node keeps for its next starts, in quarters; one it does not keep
/// is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct StartStocks {
    /// The VMM processes.
    pub processes_4ths: Option<u32>,
    /// The network slots.
    pub slots_4ths: Option<u32>,
}

impl StartStocks {
    /// The quarters that the emptier stock lacks: a start waits for what is not ready.
    pub fn lacking_4ths(&self) -> u32 {
        let lacking = |stock: Option<u32>| stock.map_or(0, |ready| 4u32.saturating_sub(ready));
        lacking(self.processes_4ths).max(lacking(self.slots_4ths))
    }
}

/// What a node states of itself that has nothing to do with its room, its name or what it holds.
/// Nodes of one kind state the same, so a cell keeps one copy for all of them, and what one node
/// of them can serve all of them can. Lists are sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct NodeTraits {
    /// Its placement domain.
    pub domain: DomainId,
    /// Its kind, where its capabilities name exactly one.
    pub kind: Option<NodeKind>,
    /// Its capabilities.
    pub capabilities: Vec<String>,
    /// The CPU templates it runs: its current one and those it qualified.
    pub cpu_templates: Vec<String>,
    /// The restore formats it reads.
    pub restore_formats: Vec<RestoreFormat>,
    /// The origins it reads.
    pub origins: Vec<String>,
    /// The remote memory backends it serves now.
    pub memory_backends: Vec<String>,
    /// Those withdrawn while its remote process is down.
    pub withdrawn_memory_backends: Vec<String>,
    /// The root realizations it serves now.
    pub root_realizations: Vec<String>,
    /// Those withdrawn while its remote process is down.
    pub withdrawn_root_realizations: Vec<String>,
    /// The agent wire majors it restores.
    pub agent_wire_majors: Vec<u32>,
    /// Its live-mount providers, by name.
    pub mounts: Vec<MountProvider>,
    /// The meanings of its catalog, by name.
    pub catalog: Vec<ResourceMeaning>,
}

/// A node as one round's analysis reads it: the traits of its inventory and the condition of
/// its last report. A copy shares everything but its room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeSnapshot {
    /// The node.
    pub key: NodeKey,
    /// Its tag, which the sandboxes it makes carry.
    pub tag: NodeTag,
    /// What it states of itself.
    pub traits: Arc<NodeTraits>,
    /// Heard within its silent beats, on an open stream.
    pub live: bool,
    /// Live, opened, fresh, not draining: a target for new creates.
    pub placeable: bool,
    /// Its beat is overdue. It may be late or gone: a create sent to it now may be in doubt for
    /// as long as it takes to know, so it gets wait tickets, which leave no doubt, and no direct
    /// attempt, and it ranks behind the nodes that speak.
    pub quiet: bool,
    /// Its operator drains it.
    pub operator_drain: bool,
    /// What it sells.
    pub allocatable: ResourceVector,
    /// Allocatable less committed and offered.
    pub free: ResourceVector,
    /// Its host pressure.
    pub pressure: PressureLevel,
    /// Its network is degraded.
    pub traffic_degraded: bool,
    /// The creates and starts it has under way, as it last reported.
    pub starting: u32,
    /// The free disk of the fuller of its two trees, its sandboxes' and its artifacts', in MiB;
    /// none until it states it.
    pub free_disk_mib: Option<u64>,
    /// The mounts each provider of its traits holds now, in their order; one left out holds none.
    pub mounts_held: Vec<u32>,
    /// The templates it holds, by reference; `None` until it publishes its holdings.
    pub holdings: Option<SharedMap<Arc<str>, Holding>>,
    /// It holds more templates than it may name: one it does not name may be held.
    pub holdings_cut: bool,
    /// Its holdings revision.
    pub holdings_revision: u64,
    /// The memory images it holds decoded, and whether each is mapped.
    pub images: Arc<BTreeMap<ArtifactId, bool>>,
    /// Its capacity revision.
    pub capacity_revision: u64,
    /// Its measured host memory.
    pub host_memory: Option<HostMemory>,
    /// How busy its CPUs are; `None` where it does not tell.
    pub host_cpu: Option<HostCpu>,
    /// How full its stocks for the next starts are; `None` where it does not tell.
    pub start_stocks: Option<StartStocks>,
    /// Its warm stock, by tenant and key.
    pub warm_stock: SharedMap<StockKey, WarmStock>,
    /// What this replica remembers of its refusals.
    pub refusals: Arc<RefusalMemory>,
}

impl NodeSnapshot {
    /// An open and empty node of `traits` that sells `allocatable` and stated nothing else yet.
    pub fn open(
        key: NodeKey,
        tag: NodeTag,
        traits: Arc<NodeTraits>,
        allocatable: ResourceVector,
    ) -> Self {
        NodeSnapshot {
            key,
            tag,
            traits,
            live: true,
            placeable: true,
            quiet: false,
            operator_drain: false,
            free: allocatable.clone(),
            allocatable,
            pressure: PressureLevel::Normal,
            traffic_degraded: false,
            starting: 0,
            free_disk_mib: None,
            mounts_held: Vec::new(),
            holdings: None,
            holdings_cut: false,
            holdings_revision: 0,
            images: Arc::default(),
            capacity_revision: 0,
            host_memory: None,
            host_cpu: None,
            start_stocks: None,
            warm_stock: SharedMap::new(),
            refusals: Arc::default(),
        }
    }

    /// The node's revisions, as refusal memory reads them.
    pub fn revisions(&self) -> NodeRevisions {
        NodeRevisions {
            incarnation: self.key.incarnation,
            capacity_revision: self.capacity_revision,
            holdings_revision: self.holdings_revision,
        }
    }

    /// How many starts that `constraints` bind the mount providers they name have room for now,
    /// beside what `claimed` takes; without end where they name none.
    pub fn mount_copies(&self, constraints: &PlacementConstraints, claimed: &[MountDemand]) -> u64 {
        let copies = constraints.mounts.iter().map(|mount| {
            let Some((index, room)) = self.traits.provider(&mount.provider) else {
                return 0;
            };
            let held = self.mounts_held.get(index).copied().unwrap_or(0);
            let of_it = claimed.iter().filter(|at| at.provider == mount.provider);
            let taken = of_it.fold(held, |sum, at| sum.saturating_add(at.count));
            u64::from(room.max_mounts.saturating_sub(taken) / mount.count.max(1))
        });
        copies.min().unwrap_or(u64::MAX)
    }

    /// How near the node is to the template it holds under `key`.
    pub fn template_distance(&self, key: Option<&str>) -> TemplateDistance {
        key.zip(self.holdings.as_ref())
            .and_then(|(key, holdings)| holdings.get(key))
            .map_or(TemplateDistance::NotHeld, |holding| {
                holding.flags.distance()
            })
    }

    /// How near the node is to the memory `constraints` name: the image itself, or its base.
    pub fn memory_distance(&self, constraints: &PlacementConstraints) -> MemoryDistance {
        [&constraints.memory_image, &constraints.memory_base]
            .into_iter()
            .flatten()
            .map(|image| match self.images.get(image) {
                Some(true) => MemoryDistance::Mapped,
                Some(false) => MemoryDistance::Decoded,
                None => MemoryDistance::None,
            })
            .min()
            .unwrap_or(MemoryDistance::None)
    }

    /// Whether the node holds `image` decoded.
    pub fn holds_image(&self, image: Option<&ArtifactId>) -> bool {
        image.is_some_and(|image| self.images.contains_key(image))
    }

    /// The use of the node after placing `request` beside `claims`, in parts per million and at
    /// most a million: the larger of the busiest resource `request` names and the measured host
    /// memory use. A resource the request does not name is left out: a node with no network slot
    /// left is not full for a create that needs none.
    pub fn use_after_ppm(&self, claims: &ResourceVector, request: &ResourceVector) -> u64 {
        let sold = request
            .iter()
            .map(|(name, asked)| {
                let total = self.allocatable.quantity(name);
                let room = self
                    .free
                    .quantity(name)
                    .saturating_sub(claims.quantity(name));
                share_ppm(
                    u128::from(total.saturating_sub(room)) + u128::from(asked),
                    total,
                )
            })
            .max()
            .unwrap_or(0);
        let host = self
            .host_memory
            .filter(|memory| memory.total_mib > 0)
            .map_or(0, |memory| {
                share_ppm(u128::from(memory.used_mib), memory.total_mib)
            });
        sold.max(host)
    }

    /// The band the node ranks by where its faults give it `faults`.
    pub fn band(&self, faults: FaultBand) -> FaultBand {
        if self.quiet { FaultBand::WORST } else { faults }
    }

    /// How much of `request` the node has no room for beside `claims`, of the resource it lacks
    /// most of: in parts per million of what is asked.
    pub fn lacking_ppm(&self, claims: &ResourceVector, request: &ResourceVector) -> u64 {
        request
            .iter()
            .map(|(name, asked)| {
                let held = claims.quantity(name);
                let room = self.free.quantity(name).saturating_sub(held);
                share_ppm(u128::from(asked.saturating_sub(room)), asked)
            })
            .max()
            .unwrap_or(0)
    }
}

/// `used` of `total` in parts per million, at most a million; of nothing, all of it is used.
fn share_ppm(used: u128, total: u64) -> u64 {
    if total == 0 {
        return u64::from(PPM);
    }
    let ppm = used * u128::from(PPM) / u128::from(total);
    u64::try_from(ppm).map_or(u64::from(PPM), |ppm| ppm.min(u64::from(PPM)))
}

/// One create as the analysis reads it.
#[derive(Clone, Copy, Debug)]
pub struct CreateDemand<'a> {
    /// The operation.
    pub operation: OperationId,
    /// The placement domain.
    pub domain: &'a DomainId,
    /// The resources it needs.
    pub request: &'a ResourceVector,
    /// What each requested resource means.
    pub meanings: &'a [ResourceMeaning],
    /// What the node must present.
    pub constraints: &'a PlacementConstraints,
    /// The holdings reference of its template or registered template.
    pub template_key: Option<&'a str>,
    /// What refusals may name of it.
    pub refusal: RefusalQuery<'a>,
    /// The stock a stock build adds to.
    pub stock_key: Option<&'a StockKey>,
}

/// What this replica knows of a node beyond its snapshot, for one create.
#[derive(Clone, Copy, Debug)]
pub struct NodeContext<'a> {
    /// The instant of the analysis.
    pub now: UnixMs,
    /// This replica's claims in flight at the node.
    pub claims: &'a ResourceVector,
    /// The places at mount providers that those claims take.
    pub mounts_claimed: &'a [MountDemand],
    /// The node's refusal memory.
    pub refusals: &'a RefusalMemory,
    /// The create's fault band at the node.
    pub band: FaultBand,
    /// The node's gate.
    pub gate: Gate,
    /// The operation already tried the node.
    pub tried: bool,
    /// A stock build: the node is marked at its warm ceiling.
    pub at_warm_ceiling: bool,
    /// A stock build: stock of the key this replica sent and no report shows yet.
    pub stock_sent: u64,
    /// A stock build: idle stock of the key this replica took and no report shows gone yet.
    pub stock_taken: u64,
}

/// Why a node cannot take a create.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Infeasibility {
    /// Not live, opened, fresh and open, and no node that would take it again.
    NotPlaceable,
    /// It drains and would take the create if it did not: drains end.
    Draining,
    /// Another domain.
    OtherDomain,
    /// The create is pinned elsewhere.
    Pinned,
    /// Another kind of node.
    Kind,
    /// A constraint the node does not meet.
    Constraint,
    /// The node withdrew a backend the create needs while its remote process is down.
    WithdrawnBackend,
    /// A live refusal takes the node out.
    Refused,
    /// Its catalog disagrees with the create's meanings.
    Catalog,
    /// Its allocatable cannot hold the request.
    TooSmall,
}

/// A node's standing for one create. It names no node and holds no pointer: a walk looks at many
/// nodes and keeps a few.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Assessment {
    /// The node cannot take it.
    Infeasible(Infeasibility),
    /// The node counts as feasible, with its standing and score.
    Feasible(Standing, Score),
}

fn contains(list: &[String], item: &str) -> bool {
    list.binary_search_by(|entry| entry.as_str().cmp(item))
        .is_ok()
}

impl NodeTraits {
    /// Whether the node offered one of `backends` until its remote process stopped serving it.
    pub fn withdrew_memory(&self, backends: &[String]) -> bool {
        any_offered(backends, &self.withdrawn_memory_backends)
    }
}

fn any_offered(wanted: &[String], offered: &[String]) -> bool {
    wanted.iter().any(|item| contains(offered, item))
}

/// The constraint a node does not meet, and what the create asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unmet<'a> {
    /// The create is pinned to another node.
    Pinned,
    /// The node is of another kind.
    Kind(VirtRequirement),
    /// A capability the node does not have.
    Capability(&'a str),
    /// A CPU template it does not run.
    CpuTemplate(&'a str),
    /// A restore format it does not read.
    RestoreFormat(&'a RestoreFormat),
    /// A template it published its holdings without.
    Template(&'a str),
    /// An origin it does not read.
    Origin(&'a str),
    /// Memory backends it serves none of; whether it withdrew one while its remote process is
    /// down.
    MemoryBackends(&'a [String], bool),
    /// Root realizations it serves none of; whether it withdrew one.
    RootRealizations(&'a [String], bool),
    /// An agent wire major it does not restore.
    AgentWire(u32),
    /// A mount provider it does not have, or that holds fewer mounts than the start needs;
    /// whether it only withdrew it while its server is down.
    MountProvider(&'a str, bool),
}

impl From<Unmet<'_>> for Infeasibility {
    fn from(unmet: Unmet<'_>) -> Self {
        match unmet {
            Unmet::Pinned => Infeasibility::Pinned,
            Unmet::Kind(_) => Infeasibility::Kind,
            Unmet::MemoryBackends(_, true)
            | Unmet::RootRealizations(_, true)
            | Unmet::MountProvider(_, true) => Infeasibility::WithdrawnBackend,
            _ => Infeasibility::Constraint,
        }
    }
}

/// The first of `constraints` that `node` does not meet, whatever its room; `template_key` is
/// the holdings reference of the create's template. The scheduler filters the nodes by it, and
/// a node judges by it what it is sent.
pub fn unmet_constraint<'a>(
    node: &NodeSnapshot,
    constraints: &'a PlacementConstraints,
    template_key: Option<&'a str>,
) -> Option<Unmet<'a>> {
    unmet(&node.traits, Some(node), constraints, template_key)
}

/// Whether the traits of a node settle by themselves whether it meets `constraints`: every node
/// of those traits then answers alike.
pub fn settled_by_traits(constraints: &PlacementConstraints) -> bool {
    constraints.pinned_node.is_none()
        && constraints.template.is_none()
        && constraints.memory_image.is_none()
}

/// The first of `constraints`, which [traits settle](settled_by_traits), that a node of `traits`
/// does not meet.
pub fn unmet_trait<'a>(
    traits: &NodeTraits,
    constraints: &'a PlacementConstraints,
) -> Option<Unmet<'a>> {
    unmet(traits, None, constraints, None)
}

/// The checks in their one order, which a refusal's subject depends on. What a node's name and
/// holdings decide is asked of `node`.
fn unmet<'a>(
    traits: &NodeTraits,
    node: Option<&NodeSnapshot>,
    constraints: &'a PlacementConstraints,
    template_key: Option<&'a str>,
) -> Option<Unmet<'a>> {
    if let (Some(node), Some(pinned)) = (node, &constraints.pinned_node)
        && *pinned != node.key.node_id
    {
        return Some(Unmet::Pinned);
    }
    if constraints.virt != VirtRequirement::Any
        && !traits
            .kind
            .is_some_and(|kind| constraints.virt.admits(kind))
    {
        return Some(Unmet::Kind(constraints.virt));
    }
    if let Some(capability) = constraints
        .required_capabilities
        .iter()
        .find(|capability| !contains(&traits.capabilities, capability))
    {
        return Some(Unmet::Capability(capability));
    }
    if let Some(template) = &constraints.cpu_template
        && !contains(&traits.cpu_templates, template)
    {
        return Some(Unmet::CpuTemplate(template));
    }
    if let Some(saved) = &constraints.restore_format
        && !traits.restore_formats.iter().any(|read| read.reads(saved))
    {
        return Some(Unmet::RestoreFormat(saved));
    }
    if constraints.template.is_some()
        && let (Some(node), Some(key)) = (node, template_key)
        && let Some(holdings) = &node.holdings
        && !node.holdings_cut
        && !holdings.contains_key(key)
    {
        return Some(Unmet::Template(key));
    }
    if let Some(origin) = &constraints.origin
        && !contains(&traits.origins, origin)
    {
        return Some(Unmet::Origin(origin));
    }
    let backends = &constraints.memory_backends;
    if !backends.is_empty()
        && !node.is_some_and(|node| node.holds_image(constraints.memory_image.as_ref()))
        && !any_offered(backends, &traits.memory_backends)
    {
        let withdrawn = traits.withdrew_memory(backends);
        return Some(Unmet::MemoryBackends(backends, withdrawn));
    }
    let roots = &constraints.root_realizations;
    if !roots.is_empty() && !any_offered(roots, &traits.root_realizations) {
        let withdrawn = any_offered(roots, &traits.withdrawn_root_realizations);
        return Some(Unmet::RootRealizations(roots, withdrawn));
    }
    if let Some(major) = constraints.agent_wire_major
        && !traits.agent_wire_majors.contains(&major)
    {
        return Some(Unmet::AgentWire(major));
    }
    // A provider the node never serves so many mounts of is named before one that comes back.
    let mut withdrawn = None;
    for mount in &constraints.mounts {
        match traits.provider(&mount.provider) {
            Some((_, room)) if room.max_mounts >= mount.count => {
                if room.withdrawn {
                    withdrawn = withdrawn.or(Some(Unmet::MountProvider(&mount.provider, true)));
                }
            }
            _ => return Some(Unmet::MountProvider(&mount.provider, false)),
        }
    }
    withdrawn
}

impl AsRef<NodeTraits> for NodeTraits {
    fn as_ref(&self) -> &NodeTraits {
        self
    }
}

impl NodeTraits {
    /// The live-mount provider of a name, and its place in the list.
    fn provider(&self, name: &str) -> Option<(usize, &MountProvider)> {
        let index = self
            .mounts
            .binary_search_by(|provider| provider.name.as_str().cmp(name))
            .ok()?;
        Some((index, self.mounts.get(index)?))
    }
}

/// Buckets of use: a node's use after a placement is read to 1/64 of the node, so nodes about
/// as full as each other tie and the stable tie of the operation and the node spreads a burst
/// among them.
const FILL_BUCKETS: u64 = 64;

/// The first fill rank of a node without room now: past every node with some.
const FILL_NO_ROOM: u32 = 3 * (FILL_BUCKETS as u32 + 1);

/// The fill rank of a node whose use after placement is `use_ppm`; less ranks better. Below the
/// low level the emptiest node ranks first, so every node reaches that level before one is
/// filled past it; between the levels the fullest, so other nodes keep the room a large create
/// needs; above the high level the emptiest again.
pub fn fill_rank(use_ppm: u64, settings: &PlacementSettings) -> u32 {
    let use_ppm = use_ppm.min(u64::from(PPM));
    let level = |percent: u8| u64::from(percent) * (u64::from(PPM) / 100);
    let tier = FILL_BUCKETS as u32 + 1;
    let bucket = bucket_of(use_ppm);
    if use_ppm < level(settings.fill_low_percent) {
        bucket
    } else if use_ppm <= level(settings.fill_high_percent) {
        tier + (FILL_BUCKETS as u32 - bucket)
    } else {
        2 * tier + bucket
    }
}

/// The fill rank of a node with room whose CPUs are past their limit: in the tier of the nodes above
/// the high level, whatever it sold, the less busy one first.
pub fn cpu_full_rank(cpu: &HostCpu) -> u32 {
    let tier = FILL_BUCKETS as u32 + 1;
    2 * tier + cpu.busy_64ths.min(FILL_BUCKETS as u32)
}

/// The fill rank of a node that lacks room now for `lacking_ppm` of what a create asks: past
/// every node with room, and the one that lacks least first, since that much has to end there
/// before the create can start.
pub fn no_room_rank(lacking_ppm: u64) -> u32 {
    FILL_NO_ROOM + bucket_of(lacking_ppm)
}

/// The bucket of a use, rounded down.
fn bucket_of(use_ppm: u64) -> u32 {
    let bucket = use_ppm.saturating_mul(FILL_BUCKETS) / u64::from(PPM);
    u32::try_from(bucket.min(FILL_BUCKETS)).unwrap_or(FILL_BUCKETS as u32)
}

/// Why a node could not take a create if it were open and empty; `None` where it could.
fn unfit(
    node: &NodeSnapshot,
    context: &NodeContext<'_>,
    demand: &CreateDemand<'_>,
) -> Option<Infeasibility> {
    if node.traits.domain != *demand.domain {
        return Some(Infeasibility::OtherDomain);
    }
    if let Some(unmet) = unmet_constraint(node, demand.constraints, demand.template_key) {
        return Some(unmet.into());
    }
    let mut query = demand.refusal;
    query.holds_image = node.holds_image(demand.constraints.memory_image.as_ref());
    if context
        .refusals
        .excludes(&query, &node.revisions(), context.now)
    {
        return Some(Infeasibility::Refused);
    }
    if !catalog_agrees(&node.traits.catalog, demand.meanings) {
        return Some(Infeasibility::Catalog);
    }
    (!demand.request.fits_in(&node.allocatable)).then_some(Infeasibility::TooSmall)
}

/// Assesses one node for one create.
pub fn assess(
    node: &NodeSnapshot,
    context: &NodeContext<'_>,
    demand: &CreateDemand<'_>,
    settings: &PlacementSettings,
) -> Assessment {
    if !node.placeable {
        let returns = node.live && unfit(node, context, demand).is_none();
        return Assessment::Infeasible(if returns {
            Infeasibility::Draining
        } else {
            Infeasibility::NotPlaceable
        });
    }
    if let Some(why) = unfit(node, context, demand) {
        return Assessment::Infeasible(why);
    }
    let revisions = node.revisions();
    let room_now = demand.request.fits_in_less(&node.free, context.claims);
    let standing = if context.tried {
        Standing::Tried
    } else if context.gate == Gate::Shut {
        Standing::Shut
    } else if room_now
        && !node.quiet
        && !context
            .refusals
            .capacity_refused(demand.refusal.shape, &revisions, context.now)
        && node.mount_copies(demand.constraints, context.mounts_claimed) > 0
    {
        Standing::Immediate
    } else {
        Standing::Feasible
    };
    let use_ppm = node.use_after_ppm(context.claims, demand.request);
    // A node past its CPU limit is full like one that sold nearly all, and what it holds draws no
    // more creates to it than to such a one.
    let busy = node.host_cpu.filter(HostCpu::is_past_limit);
    let far = busy.is_some() || use_ppm.saturating_mul(64) / u64::from(PPM) > LOCALITY_BUCKET_LIMIT;
    let template = if far {
        TemplateDistance::NotHeld
    } else {
        node.template_distance(demand.template_key)
    };
    let memory = if far {
        MemoryDistance::None
    } else {
        node.memory_distance(demand.constraints)
    };
    let (at_warm_ceiling, stock_of_key) = match demand.stock_key {
        Some(key) => {
            let held = node.warm_stock.get(key).copied().unwrap_or_default();
            let stock = held
                .ready
                .saturating_sub(context.stock_taken)
                .saturating_add(held.creating)
                .saturating_add(context.stock_sent);
            (
                context.at_warm_ceiling,
                u32::try_from(stock).unwrap_or(u32::MAX),
            )
        }
        None => (false, 0),
    };
    Assessment::Feasible(
        standing,
        Score {
            traffic_degraded: node.traffic_degraded,
            fault_band: node.band(context.band),
            pressure: node.pressure,
            at_warm_ceiling,
            stock_of_key,
            template,
            memory,
            fill: match busy {
                _ if !room_now => no_room_rank(node.lacking_ppm(context.claims, demand.request)),
                Some(cpu) => cpu_full_rank(&cpu),
                None => fill_rank(use_ppm, settings),
            },
            stocks_lacking: (node.start_stocks).map_or(0, |stocks| stocks.lacking_4ths()),
        },
    )
}

/// The best `SELECTOR_KEEP` candidates of a set, best first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BestOf {
    kept: Vec<Candidate>,
}

impl BestOf {
    /// Offers `node`, which stands at `standing` with `score` for `operation`; it is kept while
    /// it is among the best. Nothing of a node is copied, and no tie is worked out, before the
    /// score alone lets it in.
    pub fn offer(
        &mut self,
        operation: &OperationId,
        node: &NodeKey,
        standing: Standing,
        score: Score,
    ) {
        if self.kept.len() >= SELECTOR_KEEP
            && self.kept.last().is_some_and(|last| last.rank.score < score)
        {
            return;
        }
        let tie = stable_tie(operation, &node.node_id);
        let index = self
            .kept
            .partition_point(|kept| kept.rank.order(&score, tie, node).is_le());
        if index >= SELECTOR_KEEP {
            return;
        }
        self.kept.truncate(SELECTOR_KEEP - 1);
        self.kept.insert(
            index,
            Candidate {
                standing,
                rank: RankKey {
                    score,
                    tie,
                    node: node.clone(),
                },
            },
        );
    }

    /// The kept candidates, best first.
    pub fn into_vec(self) -> Vec<Candidate> {
        self.kept
    }

    /// The kept candidates, best first.
    pub fn as_slice(&self) -> &[Candidate] {
        &self.kept
    }
}

/// Keeps the best of the immediate and the feasible candidates a walk finds, and what the
/// others showed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selector {
    immediate: BestOf,
    feasible: BestOf,
    immediate_seen: usize,
    usable_seen: usize,
    feasible_seen: usize,
    shut_seen: usize,
    placeable_seen: usize,
    returning_seen: usize,
}

/// What a create does after its walk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    /// Candidates, best first: the immediate ones (for a direct attempt) and the feasible ones
    /// (for wait tickets; the immediate ones among them).
    Candidates {
        /// Immediate candidates.
        immediate: Vec<Candidate>,
        /// Feasible candidates.
        feasible: Vec<Candidate>,
    },
    /// No node can ever take it: it ends `unsupported`.
    Unsupported,
    /// No active node is in view, the node it names is not, or a node that could take it drains
    /// or withdrew a backend it needs: it returns to the queue.
    Requeue,
    /// Every feasible node is tripped with its trial out: it waits for a trial to end.
    AwaitingTrial,
    /// Every feasible node was tried: it ends unplaced.
    Unplaced(Unplaced),
}

impl Selector {
    /// An empty selector.
    pub fn new() -> Self {
        Selector::default()
    }

    /// Takes the assessment of `node` for `operation`.
    pub fn offer(&mut self, operation: &OperationId, node: &NodeKey, assessment: Assessment) {
        match assessment {
            Assessment::Infeasible(why) => {
                // A create that names its node is judged by that node alone: any other is
                // no node that could take it, and says nothing of whether one can.
                if !matches!(why, Infeasibility::NotPlaceable | Infeasibility::Pinned) {
                    self.placeable_seen += 1;
                }
                if matches!(
                    why,
                    Infeasibility::Draining | Infeasibility::WithdrawnBackend
                ) {
                    self.returning_seen += 1;
                }
            }
            Assessment::Feasible(standing, score) => {
                self.placeable_seen += 1;
                self.feasible_seen += 1;
                match standing {
                    Standing::Immediate => {
                        self.immediate_seen += 1;
                        self.usable_seen += 1;
                        self.immediate.offer(operation, node, standing, score);
                        self.feasible.offer(operation, node, standing, score);
                    }
                    Standing::Feasible => {
                        self.usable_seen += 1;
                        self.feasible.offer(operation, node, standing, score);
                    }
                    Standing::Shut => self.shut_seen += 1,
                    Standing::Tried | Standing::Infeasible => {}
                }
            }
        }
    }

    /// How many immediate candidates the walk found.
    pub fn immediate_found(&self) -> usize {
        self.immediate_seen
    }

    /// How many candidates the walk found, with room now or without: not the nodes the operation
    /// tried, nor those whose trial is out.
    pub fn usable_found(&self) -> usize {
        self.usable_seen
    }

    /// What the create does, given what its attempts showed.
    pub fn finish(self, attempts: AttemptSummary) -> Selection {
        if !self.feasible.as_slice().is_empty() {
            return Selection::Candidates {
                immediate: self.immediate.into_vec(),
                feasible: self.feasible.into_vec(),
            };
        }
        if self.feasible_seen == 0 {
            return if self.placeable_seen == 0 || self.returning_seen > 0 {
                Selection::Requeue
            } else {
                Selection::Unsupported
            };
        }
        if self.shut_seen > 0 {
            Selection::AwaitingTrial
        } else {
            Selection::Unplaced(Unplaced::of(attempts))
        }
    }
}

/// How many rounds the network of a [`SampleWalk`] has.
const WALK_ROUNDS: usize = 4;

/// The step between two keys of a walk, and between the seeds of two walks of one operation.
const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;

/// A pseudo-random walk of a node list picked by the operation: every index once, in an order
/// the operation fixes, with no allocation.
///
/// The order is a keyed permutation (a Feistel network over the next power of four, whose
/// indexes past the list are walked over), so neighbours in the walk have no relation. The node
/// list is sorted by name and names follow racks and host types: a walk with one fixed distance
/// between its steps could look at one place of every rack only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SampleWalk {
    len: u64,
    step: u64,
    /// Bits of each half of an index.
    half: u32,
    keys: [u64; WALK_ROUNDS],
}

impl SampleWalk {
    /// The walk of a list of `len` nodes for `operation`; `salt` tells two walks of one
    /// operation apart.
    pub fn new(operation: &OperationId, salt: u64, len: usize) -> Self {
        let len = len as u64;
        let bits = u64::BITS - len.saturating_sub(1).leading_zeros();
        let mut seed =
            fnv1a(FNV_OFFSET, operation.as_bytes()).wrapping_add(salt.wrapping_mul(mix64(GOLDEN)));
        let keys = std::array::from_fn(|_| {
            seed = seed.wrapping_add(GOLDEN);
            mix64(seed)
        });
        SampleWalk {
            len,
            step: 0,
            half: bits.div_ceil(2).max(1),
            keys,
        }
    }

    /// One pass of the network: a bijection of the indexes of two halves.
    fn permute(&self, index: u64) -> u64 {
        let mask = (1u64 << self.half) - 1;
        let (mut left, mut right) = (index >> self.half, index & mask);
        for key in self.keys {
            (left, right) = (right, left ^ (mix64(right.wrapping_add(key)) & mask));
        }
        left << self.half | right
    }
}

impl Iterator for SampleWalk {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        if self.step >= self.len {
            return None;
        }
        // The cycle through an index inside the list comes back inside it, at that index at the
        // latest, and two starts end at two indexes.
        let mut index = self.permute(self.step);
        while index >= self.len {
            index = self.permute(index);
        }
        self.step += 1;
        usize::try_from(index).ok()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = usize::try_from(self.len - self.step).unwrap_or(usize::MAX);
        (left, Some(left))
    }
}

/// `count` places of a list of `len` nodes for `operation`, in order: one in each of `count`
/// equal parts of the list, picked at random. Counting what stands there tells of the whole list
/// what a random sample of the size does, and names that follow racks and host types make no
/// kind of node rarer in it than in the list. A list of `count` nodes or fewer is walked whole.
pub fn spread_places(
    operation: &OperationId,
    len: usize,
    count: usize,
) -> impl Iterator<Item = usize> {
    let seed = fnv1a(FNV_OFFSET, operation.as_bytes());
    let count = count.min(len);
    let start = move |part: usize| (part as u128 * len as u128 / count as u128) as usize;
    (0..count).map(move |part| {
        let (first, past) = (start(part), start(part + 1));
        let drawn = mix64(seed.wrapping_add((part as u64).wrapping_mul(GOLDEN)));
        first + ((u128::from(drawn) * (past - first) as u128) >> 64) as usize
    })
}

/// Whether a create ranks the whole node list rather than a sample: a list of at most 16
/// nodes, or a stock build.
pub fn ranks_whole_list(len: usize, stock_build: bool) -> bool {
    len <= RANK_WHOLE_LIST_AT_MOST || stock_build
}

fn put_text(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(&(text.len() as u64).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
}

fn put_list(out: &mut Vec<u8>, list: &[String]) {
    out.extend_from_slice(&(list.len() as u64).to_le_bytes());
    for item in list {
        put_text(out, item);
    }
}

fn put_option(out: &mut Vec<u8>, text: Option<String>) {
    match text {
        Some(text) => {
            out.push(1);
            put_text(out, &text);
        }
        None => out.push(0),
    }
}

fn truncate(digest: ContentDigest) -> [u8; 16] {
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest.as_bytes()[..16]);
    out
}

/// The shape digest of a create: its request, meanings and constraints, each field framed by
/// its length.
pub fn shape_digest(
    request: &ResourceVector,
    meanings: &[ResourceMeaning],
    constraints: &PlacementConstraints,
) -> ShapeDigest {
    let mut out = Vec::with_capacity(256);
    out.extend_from_slice(&(request.len() as u64).to_le_bytes());
    for (name, quantity) in request.iter() {
        put_text(&mut out, name.as_str());
        out.extend_from_slice(&quantity.to_le_bytes());
    }
    out.extend_from_slice(&(meanings.len() as u64).to_le_bytes());
    for meaning in meanings {
        put_text(&mut out, meaning.name.as_str());
        out.extend_from_slice(&meaning.descriptor_digest);
    }
    let c = constraints;
    put_list(&mut out, &c.required_capabilities);
    put_option(&mut out, c.pinned_node.as_ref().map(ToString::to_string));
    put_option(&mut out, c.cpu_template.clone());
    put_option(
        &mut out,
        c.restore_format
            .as_ref()
            .map(|format| format!("{}@{}", format.family, format.revision)),
    );
    put_option(&mut out, c.template.as_ref().map(ToString::to_string));
    put_option(&mut out, c.origin.clone());
    put_list(&mut out, &c.memory_backends);
    put_list(&mut out, &c.root_realizations);
    put_option(&mut out, c.memory_image.as_ref().map(ToString::to_string));
    put_option(&mut out, c.agent_wire_major.map(|major| major.to_string()));
    put_text(&mut out, c.virt.as_str());
    out.extend_from_slice(&(c.mounts.len() as u64).to_le_bytes());
    for mount in &c.mounts {
        put_text(&mut out, &mount.provider);
        out.extend_from_slice(&mount.count.to_le_bytes());
    }
    put_option(
        &mut out,
        c.registered_template.as_ref().map(ToString::to_string),
    );
    put_option(&mut out, c.memory_base.as_ref().map(ToString::to_string));
    ShapeDigest(truncate(ContentDigest::of_bytes(&out)))
}

/// The digest of a create's encoded workload.
pub fn workload_digest(workload: &[u8]) -> WorkloadDigest {
    WorkloadDigest(truncate(ContentDigest::of_bytes(workload)))
}

#[cfg(test)]
#[path = "analysis.test.rs"]
mod tests;
