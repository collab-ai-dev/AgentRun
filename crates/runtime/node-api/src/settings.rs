//! What the node's interfaces run with beside the engine: the facts the node file and the host
//! give, and the bounds of the fact and placement streams.

use std::time::Duration;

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
}

impl Default for PlacementBounds {
    fn default() -> Self {
        PlacementBounds {
            workers: 32,
            worker_queue_capacity: 256,
            event_capacity: 1_024,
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
}

impl Default for NodeApiSettings {
    fn default() -> Self {
        NodeApiSettings {
            version: String::new(),
            data_plane_address: String::new(),
            domain_id: String::new(),
            capabilities: Vec::new(),
            agent_wires: vec!["1.0".to_owned()],
            cpu_template: String::new(),
            host: HostFacts::default(),
            beat_interval: Duration::from_secs(5),
            fact_streams: 64,
            placement: PlacementBounds::default(),
            opening_wait: Duration::from_secs(10),
            native_network: false,
            resolver: None,
        }
    }
}
