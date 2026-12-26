//! What every job of the worker reaches: its settings, its clients behind their traits, the fact
//! view, the derived state and the tenure. Production and tests differ only in the [`Ports`].

use std::sync::Arc;

use agentrun_cp_derived::{DeadlineMirror, DerivedBackend};
use agentrun_internal_api::seal::SealKeys;
use arc_swap::ArcSwap;

use crate::api::{MigratorApi, WarmApi};
use crate::clock::Clock;
use crate::config::Settings;
use crate::directory::DirectoryReader;
use crate::facts::FactView;
use crate::metrics::AdminMetrics;
use crate::nodes::NodeApi;
use crate::quota::QuotaSink;
use crate::registry::RegistryFeed;
use crate::store::StoreApi;
use crate::tenure::Tenure;

/// The clients a worker composes.
pub trait Ports: Send + Sync + 'static {
    /// The control store.
    type Store: StoreApi + Clone;
    /// The node control verbs.
    type Nodes: NodeApi + Clone;
    /// The warm controller's API server routes.
    type Warm: WarmApi + Clone;
    /// The migrator's API server routes.
    type Migrator: MigratorApi + Clone;
    /// The fact streams.
    type Facts: FactView;
    /// The quota sink.
    type Quota: QuotaSink;
    /// The derived state's backend.
    type Derived: DerivedBackend;
}

/// Everything a job reaches.
pub struct Context<P: Ports> {
    /// The settings.
    pub settings: Settings,
    /// The control store.
    pub store: P::Store,
    /// The node registry, followed through the store's feed.
    pub registry: RegistryFeed,
    /// The nodes.
    pub nodes: P::Nodes,
    /// The warm controller's routes; none without an API server URL and its token.
    pub warm: Option<P::Warm>,
    /// The migrator's routes; none without an API server URL and its token.
    pub migrator: Option<P::Migrator>,
    /// The fact streams.
    pub facts: P::Facts,
    /// The quota sink.
    pub quota: P::Quota,
    /// The deadline mirror.
    pub deadlines: DeadlineMirror<P::Derived>,
    /// The directory that the API servers write.
    pub directory: DirectoryReader<P::Derived>,
    /// The clocks.
    pub clock: Arc<dyn Clock>,
    /// The cell tenure.
    pub tenure: Tenure,
    /// The metric families.
    pub metrics: &'static AdminMetrics,
    /// The keys a toolkit build's sealed source opens under; empty, no build is sent again.
    pub toolkit_seal: Arc<ArcSwap<SealKeys>>,
}

impl<P: Ports> std::fmt::Debug for Context<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("settings", &self.settings)
            .field("tenure", &self.tenure)
            .finish_non_exhaustive()
    }
}

impl<P: Ports> Context<P> {
    /// The wall clock.
    pub fn now_ms(&self) -> i64 {
        self.clock.now_ms()
    }
}
