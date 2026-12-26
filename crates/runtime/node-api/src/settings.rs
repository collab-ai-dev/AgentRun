//! What the node's interfaces run with beside the engine: the facts the node file and the host
//! give, and the bounds of the fact and placement streams.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use agentrun_guest_wire::GuestWireVersion;
use agentrun_internal_api::models as internal;
use agentrun_node::policies::PolicyCatalog;

/// What the host probe found, as `GET /v1/info` reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct HostFacts {
    /// `/dev/kvm` is usable.
    pub kvm: bool,
    /// The host's page size in bytes.
    pub page_size: u64,
    /// The kernel tracks soft-dirty pages.
    pub soft_dirty: bool,
    /// `vhost_vsock` is loaded.
    pub vhost_vsock: bool,
}

/// The bounds of the placement channel and its creates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacementBounds {
    /// `node.placement_workers`: creates that run at once.
    pub workers: usize,
    /// `node.placement.worker_queue_capacity`: creates that wait for a worker.
    pub worker_queue_capacity: usize,
    /// `node.placement.event_capacity`: the events a channel's frames queue holds beside one
    /// place for each create the node can have in flight.
    pub event_capacity: usize,
    /// The bounds of the wait queue: `node.placement`'s tickets, live offers and scheduling
    /// classes. The offers of a turn follow the workers.
    pub queue: agentrun_placement_actor::ActorSettings,
}

impl Default for PlacementBounds {
    fn default() -> Self {
        PlacementBounds {
            workers: 32,
            worker_queue_capacity: 256,
            event_capacity: 1_024,
            queue: agentrun_placement_actor::ActorSettings::default(),
        }
    }
}

impl PlacementBounds {
    /// The creates the node holds at once: running and waiting for a worker.
    pub fn creates(&self) -> usize {
        self.workers
            .max(1)
            .saturating_add(self.worker_queue_capacity)
    }

    /// The places of a channel's frames queue.
    pub fn frames(&self) -> usize {
        self.creates().saturating_add(self.event_capacity.max(1))
    }
}

/// Where the remote process's peer endpoint key is read: the first key read is kept, and none is
/// read again until one is found.
#[derive(Clone, Default)]
pub struct PeerKey {
    read: Option<Arc<dyn Fn() -> Option<[u8; 32]> + Send + Sync>>,
    found: Arc<OnceLock<[u8; 32]>>,
}

impl PeerKey {
    /// The key `read` reads.
    pub fn new(read: impl Fn() -> Option<[u8; 32]> + Send + Sync + 'static) -> Self {
        PeerKey {
            read: Some(Arc::new(read)),
            found: Arc::new(OnceLock::new()),
        }
    }

    /// The key, where one is read; none on a node with no remote process.
    pub fn get(&self) -> Option<[u8; 32]> {
        if let Some(key) = self.found.get() {
            return Some(*key);
        }
        let key = (self.read.as_ref()?)()?;
        Some(*self.found.get_or_init(|| key))
    }
}

impl std::fmt::Debug for PeerKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PeerKey")
            .field("source", &self.read.is_some())
            .field("found", &self.found.get().is_some())
            .finish()
    }
}

/// Where the remote process's peer endpoint is read: its ID and the addresses a peer dials.
#[derive(Clone, Default)]
pub struct PeerEndpointSource {
    read: Option<
        Arc<dyn Fn() -> Option<agentrun_internal_api::models::NodePeerEndpoint> + Send + Sync>,
    >,
}

impl PeerEndpointSource {
    /// The endpoint `read` reads.
    pub fn new(
        read: impl Fn() -> Option<agentrun_internal_api::models::NodePeerEndpoint>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        PeerEndpointSource {
            read: Some(Arc::new(read)),
        }
    }

    /// The endpoint now; none on a node whose remote process serves no peer (yet).
    pub fn get(&self) -> Option<agentrun_internal_api::models::NodePeerEndpoint> {
        (self.read.as_ref()?)()
    }
}

impl std::fmt::Debug for PeerEndpointSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PeerEndpointSource")
            .field("source", &self.read.is_some())
            .finish()
    }
}

/// The interfaces' settings.
#[derive(Clone, Debug)]
pub struct NodeApiSettings {
    /// The build's version, as `GET /v1/info` reports it.
    pub version: String,
    /// The node's data-plane address, which a record's data plane names.
    pub data_plane_address: String,
    /// The node's placement domain; empty for the default domain.
    pub domain_id: String,
    /// The capabilities the inventory states (`virt.*`), beside the backend's.
    pub capabilities: Vec<String>,
    /// The guest agent wires the node restores, as `major.minor`.
    pub agent_wires: Vec<String>,
    /// The CPU template the node's guests start as.
    pub cpu_template: String,
    /// What the host probe found.
    pub host: HostFacts,
    /// The beat of the fact streams and of the placement channel's state reports.
    pub beat_interval: Duration,
    /// The fact streams the node serves at once.
    pub fact_streams: usize,
    /// The placement channel's bounds.
    pub placement: PlacementBounds,
    /// The longest a stream waits for its opening frame.
    pub opening_wait: Duration,
    /// Whether the node runs native networking: a start's network is then admitted under its
    /// policy; otherwise a start that requires a network capability is refused.
    pub native_network: bool,
    /// What resolves a registered template or a published checkpoint the node may not hold
    /// into what the engine fetches; none serves only what the node holds.
    pub resolver: Option<std::sync::Arc<dyn crate::resolve::ArtifactResolver>>,
    /// The durable origins the node reads and writes, by ID: a start that reads an origin is
    /// placed only on a node that names it.
    pub origins: Vec<String>,
    /// The remote memory backends the node's starts serve now.
    pub memory_backends: Vec<internal::RemoteMemoryBackend>,
    /// The root realizations the node's starts serve now.
    pub root_realizations: Vec<internal::RootfsRealization>,
    /// The mount plane, whose live mount providers, their limits and the mounts they hold the
    /// facts state; none states no provider.
    pub mount_plane: Option<Arc<agentrun_mounts::MountPlane>>,
    /// The template holdings the facts state; none states no holdings section, so a placement
    /// does not require the node to hold a template.
    pub templates: Option<Arc<crate::facts::TemplateHoldings>>,
    /// The remote process's peer endpoint key.
    pub peer_key: PeerKey,
    /// The remote process's peer endpoint, which the registration states.
    pub peer_endpoint: PeerEndpointSource,
    /// The remote process's provider inventory record, which the facts state; none states no
    /// inventory.
    pub range_inventory: Option<Arc<crate::facts::ProviderInventorySource>>,
    /// What the node reaches its network over now, which its inventory states among its
    /// capabilities; none states no family.
    pub network_reach: Option<Arc<dyn crate::facts::NetworkReach>>,
    /// The node's network policy catalog: a managed node's cell fills it, and on a node with
    /// native networking every start's network is bound in it, named by its effective digest.
    /// With none, a preparation hint is refused `network_unavailable`, and a native start's
    /// binding is named by its selection's digest alone.
    pub policies: Option<PolicyCatalog>,
    /// What synchronizes a tenant's catalog from the cell within a start's deadline, where a
    /// start's binding names a version the catalog does not hold; none refuses such a start
    /// `network_unavailable` at once.
    pub policy_sync: Option<Arc<dyn crate::start::PolicySync>>,
    /// The node's toolkit builds; none refuses a build as not offered here.
    pub toolkit_builds: Option<Arc<crate::toolkits::ToolkitBuilds>>,
    /// What reads whole objects of the node's durable origin; none refuses a check of stored
    /// objects as not offered here.
    pub object_checks: Option<Arc<crate::objects::ObjectChecks>>,
    /// The node's template publications; none refuses a publication as not offered here.
    pub publications: Option<Arc<crate::publish::Publications>>,
    /// The network a standalone create that names none runs under; none on a node with no
    /// native network.
    pub default_network: Option<Arc<agentrun_api::models::NetworkInput>>,
}

impl NodeApiSettings {
    /// What a start's network is bound with.
    pub(crate) fn native(&self) -> crate::start::Native {
        crate::start::Native {
            enabled: self.native_network,
            catalog: self.policies.clone(),
            default: self.default_network.clone(),
        }
    }

    /// Sets the node's default network from its default policy document (the node file's
    /// `network.default_policy`, as JSON; none is an empty selection), where the node runs a
    /// native network. A document that is no policy document is refused.
    pub fn set_default_network(
        &mut self,
        policy: Option<&serde_json::Value>,
    ) -> crate::error::Result<()> {
        if self.native_network {
            self.default_network = Some(Arc::new(crate::start::default_network(policy)?));
        }
        Ok(())
    }
}

impl Default for NodeApiSettings {
    fn default() -> Self {
        NodeApiSettings {
            version: String::new(),
            data_plane_address: String::new(),
            domain_id: String::new(),
            capabilities: Vec::new(),
            agent_wires: vec![GuestWireVersion::CURRENT.to_string()],
            cpu_template: String::new(),
            host: HostFacts::default(),
            beat_interval: agentrun_domain::NODE_BEAT,
            fact_streams: 64,
            placement: PlacementBounds::default(),
            opening_wait: Duration::from_secs(10),
            native_network: false,
            resolver: None,
            origins: Vec::new(),
            memory_backends: Vec::new(),
            root_realizations: vec![internal::RootfsRealization::Assembled],
            mount_plane: None,
            templates: None,
            peer_key: PeerKey::default(),
            peer_endpoint: PeerEndpointSource::default(),
            range_inventory: None,
            network_reach: None,
            policies: None,
            policy_sync: None,
            toolkit_builds: None,
            object_checks: None,
            publications: None,
            default_network: None,
        }
    }
}
