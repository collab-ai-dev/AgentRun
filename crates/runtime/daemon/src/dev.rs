//! The engine on the simulated backend: the development profile's backend, whose VMs live in a
//! [`SimHost`] that outlives each control process, so a restart adopts them as a node's restart
//! adopts its VMMs.

use std::sync::Arc;
use std::time::Duration;

use agentrun_error::BoxError;
use agentrun_identity::{InstanceId, NodeId};
use agentrun_node::subsystems::{GuestAgent, StartAssembly};
use agentrun_node::{
    Clock, Engine, EngineParts, EngineSettings, NodeIdentity, load_or_create_owner_key,
};
use agentrun_node_store::{StoreConfig, StoreIdentity};
use agentrun_vmm_simulated::{SimBackend, SimConfig, SimHost};

/// The engine of the development profile.
pub type DevEngine = Engine<SimBackend>;

/// What the development engine is composed of beside its settings.
pub struct DevParts {
    /// The node's ID.
    pub node_id: NodeId,
    /// The incarnation the store serves: its instance and the host's boot ID.
    pub store_identity: StoreIdentity,
    /// The simulated host the VMs live in.
    pub host: SimHost,
    /// The link to guest agents.
    pub guest: Arc<dyn GuestAgent>,
    /// The realization of starts.
    pub assembly: Arc<dyn StartAssembly>,
    /// The wall clock.
    pub clock: Arc<dyn Clock>,
    /// How long a kill waits for a simulated VMM's exit.
    pub kill_exit_bound: Duration,
}

impl std::fmt::Debug for DevParts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DevParts")
            .field("node_id", &self.node_id)
            .field("store_identity", &self.store_identity)
            .finish_non_exhaustive()
    }
}

/// Opens the node store in the settings' system directory, loads (or creates) the owner lease
/// key, builds a simulated backend over the host and the engine over both. Nothing is recovered:
/// the caller starts the engine.
pub fn open(settings: EngineSettings, parts: DevParts) -> Result<DevEngine, BoxError> {
    let store = Engine::<SimBackend>::open_store(
        StoreConfig::new(&settings.system_dir),
        parts.store_identity.clone(),
        &settings,
    )
    .map_err(BoxError::new)?;
    let key = load_or_create_owner_key(&settings.system_dir).map_err(BoxError::new)?;
    let mut config = SimConfig::new(&settings.system_dir, key.clone());
    config.kill_exit_bound = parts.kill_exit_bound;
    let backend = SimBackend::new(config, parts.host).map_err(BoxError::new)?;
    let instance: InstanceId = parts.store_identity.instance;
    let identity =
        NodeIdentity::establish(&store, parts.node_id, instance, key).map_err(BoxError::new)?;
    let mut engine_parts = EngineParts::new(
        settings,
        store,
        backend,
        identity,
        parts.guest,
        parts.assembly,
    );
    engine_parts.clock = parts.clock;
    Engine::new(engine_parts).map_err(BoxError::new)
}
