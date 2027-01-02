//! The composition: one [`NodeApi`] over an engine, its routers and its gRPC services, and what
//! every handler shares.

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use agentrun_fact_wire::node::v1 as facts;
use agentrun_fact_wire::node::v1::node_facts_server::NodeFactsServer;
use agentrun_identity::{OperationId, SandboxId, SemanticDigest};
use agentrun_metrics::Registry;
use agentrun_node::{Engine, LaneKind, Phase};
use agentrun_placement_actor::{ActorSettings, PlacementActor};
use agentrun_placement_wire::placement::v1::node_placement_server::NodePlacementServer;
use agentrun_telemetry::{InboundId, REQUEST_ID_HEADER, request_id_from_header, with_request_id};
use agentrun_ticket::TicketIssuer;
use agentrun_vmm_driver::Driver;
use axum::Router;
use axum::extract::{DefaultBodyLimit, Request};
use axum::middleware::{Next, from_fn};
use axum::response::Response;
use http::HeaderValue;
use snafu::ResultExt;

use crate::admin::OperatorRoutes;
use crate::auth::Credentials;
use crate::boundary::BODY_LIMIT;
use crate::control::ControlVerbs;
use crate::error::{NodeApiError, NotServingSnafu, Result, StoreSnafu};
use crate::facts::inventory::RemoteServes;
use crate::facts::{CatalogIndex, FactStreamServer, RosterFeed, StatePublisher};
use crate::placement::{PlacementServer, PlacementState};
use crate::public::PublicRoutes;
use crate::record::Owner;
use crate::settings::NodeApiSettings;

/// What every handler of one node shares.
pub(crate) struct Shared<D: Driver + 'static> {
    pub(crate) engine: Engine<D>,
    pub(crate) settings: NodeApiSettings,
    pub(crate) credentials: Credentials,
    pub(crate) tickets: Option<TicketIssuer>,
    pub(crate) owner: Owner,
    pub(crate) catalog: Arc<CatalogIndex>,
    pub(crate) roster: Arc<RosterFeed>,
    pub(crate) publisher: StatePublisher,
    pub(crate) placement: PlacementState,
    pub(crate) actor: Arc<PlacementActor<Engine<D>>>,
    pub(crate) streams: Arc<AtomicUsize>,
    pub(crate) inventory_revision: u64,
    /// The inventory's moves within the process, as the remote process starts or stops serving.
    pub(crate) inventory_moves: crate::facts::inventory::Revision,
    /// The template targets the cell pushed last and this node accepted.
    pub(crate) targets: parking_lot::Mutex<crate::targets::Targets>,
    /// The holds of a handoff's closure in flight, one at a time per artifact.
    pub(crate) holds: crate::mobility::HoldFlights,
    /// The startup builds this process started.
    pub(crate) prepares: Arc<crate::prepare::StartupBuilds>,
    /// The fork sources this process took.
    pub(crate) sources: Arc<crate::sources::ForkSources>,
    /// The startup checkpoints of the accepted template targets, and their lay-out.
    pub(crate) startups: Arc<crate::startups::PushedStartups>,
    /// The distribution owner of pushed templates.
    pub(crate) templates: Arc<crate::distribution::PushedTemplates>,
    /// The owner of the pushed tools, kernels and toolkit images.
    pub(crate) tools: Arc<crate::tools_push::PushedTools>,
}

impl<D: Driver + 'static> Shared<D> {
    /// Runs `call` in the lane of `lane`.
    pub(crate) async fn run<R, F>(&self, lane: LaneKind, call: F) -> Result<R>
    where
        R: Send + 'static,
        F: FnOnce(&Engine<D>) -> Result<R> + Send + 'static,
    {
        let engine = self.engine.clone();
        self.engine.lanes().run(lane, move || call(&engine)).await?
    }

    /// [`Shared::run`] of a call whose request was `received` before.
    pub(crate) async fn run_since<R, F>(
        &self,
        lane: LaneKind,
        received: agentrun_node::Received,
        call: F,
    ) -> Result<R>
    where
        R: Send + 'static,
        F: FnOnce(&Engine<D>) -> Result<R> + Send + 'static,
    {
        let engine = self.engine.clone();
        self.engine
            .lanes()
            .run_since(lane, received, move || call(&engine))
            .await?
    }

    /// Runs a take of a version of `sandbox` in the lane of takes, within its tenant's share.
    pub(crate) async fn run_take<R, F>(&self, sandbox: &SandboxId, call: F) -> Result<R>
    where
        R: Send + 'static,
        F: FnOnce(&Engine<D>) -> Result<R> + Send + 'static,
    {
        let engine = self.engine.clone();
        let lanes = self.engine.lanes();
        lanes
            .run_take(sandbox.tenant(), move || call(&engine))
            .await?
    }

    /// Runs a capture of `sandbox` in the lane of captures, within its tenant's share.
    pub(crate) async fn run_capture<R, F>(&self, sandbox: &SandboxId, call: F) -> Result<R>
    where
        R: Send + 'static,
        F: FnOnce(&Engine<D>) -> Result<R> + Send + 'static,
    {
        let engine = self.engine.clone();
        let lanes = self.engine.lanes();
        lanes
            .run_capture(sandbox.tenant(), move || call(&engine))
            .await?
    }

    /// Refuses every call while the engine takes inventory.
    pub(crate) fn serving(&self) -> Result<()> {
        match self.engine.phase() {
            Phase::Inventory => NotServingSnafu { phase: "inventory" }.fail(),
            Phase::Stopping => NotServingSnafu { phase: "stopping" }.fail(),
            Phase::Settling | Phase::Serving => Ok(()),
        }
    }

    /// What the node's vitals are read from.
    pub(crate) fn report_sources(&self) -> crate::facts::ReportSources {
        crate::facts::ReportSources {
            mount_plane: self.settings.mount_plane.clone(),
            holdings: self.settings.templates.clone(),
            startups: Some(Arc::clone(&self.startups)),
            range_provider: self
                .settings
                .range_inventory
                .clone()
                .map(|source| (source, self.settings.peer_endpoint.clone())),
        }
    }

    /// The node's inventory, stating what the remote process and the mount server serve and what
    /// the node's network reaches now.
    pub(crate) async fn inventory(&self) -> Result<facts::NodeInventory> {
        // A node that states nothing the remote process serves never asks it.
        let remote = if crate::facts::inventory::states_remote(&self.settings) {
            self.run(LaneKind::Reads, |engine| {
                Ok(RemoteServes {
                    roots: engine.offers_remote(),
                    memory: engine.offers_remote_memory(),
                })
            })
            .await?
        } else {
            RemoteServes::default()
        };
        let reach = self.settings.network_reach.as_ref();
        let standing = crate::facts::inventory::Standing {
            remote,
            reached: reach.map(|reach| reach.reached()).unwrap_or_default(),
            away: crate::facts::inventory::providers_away(self.settings.mount_plane.as_deref()),
        };
        crate::facts::inventory(
            &self.engine,
            &self.settings,
            &self.catalog,
            self.inventory_moves.at(self.inventory_revision, &standing),
            &standing,
        )
    }
}

/// Whether the journal of `sandbox` holds `operation` under `digest`: a call of it replays.
pub(crate) fn journaled<D: Driver + 'static>(
    engine: &Engine<D>,
    sandbox: &SandboxId,
    operation: &OperationId,
    digest: &SemanticDigest,
) -> Result<bool> {
    let entry = engine
        .store()
        .shard_for(sandbox)
        .journal()
        .get(operation)
        .context(StoreSnafu)?;
    Ok(entry.is_some_and(|entry| entry.record.digest.as_ref() == Some(digest)))
}

/// Every interface of one node, over its engine.
pub struct NodeApi<D: Driver + 'static> {
    shared: Arc<Shared<D>>,
}

impl<D: Driver + 'static> Clone for NodeApi<D> {
    fn clone(&self) -> Self {
        NodeApi {
            shared: Arc::clone(&self.shared),
        }
    }
}

/// The interfaces of a node, held without keeping them alive: what a part of the engine keeps,
/// since the interfaces keep the engine.
pub struct WeakNodeApi<D: Driver + 'static> {
    shared: std::sync::Weak<Shared<D>>,
}

impl<D: Driver + 'static> Clone for WeakNodeApi<D> {
    fn clone(&self) -> Self {
        WeakNodeApi {
            shared: std::sync::Weak::clone(&self.shared),
        }
    }
}

impl<D: Driver + 'static> std::fmt::Debug for WeakNodeApi<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WeakNodeApi")
            .field("alive", &(self.shared.strong_count() > 0))
            .finish()
    }
}

impl<D: Driver + 'static> WeakNodeApi<D> {
    /// The interfaces, while the process still holds them.
    pub fn upgrade(&self) -> Option<NodeApi<D>> {
        self.shared.upgrade().map(|shared| NodeApi { shared })
    }
}

impl<D: Driver + 'static> std::fmt::Debug for NodeApi<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeApi")
            .field("settings", &self.shared.settings)
            .field("credentials", &self.shared.credentials)
            .finish_non_exhaustive()
    }
}

impl<D: Driver + 'static> NodeApi<D> {
    /// The registered templates the cell's last accepted push names: what the node should hold
    /// ahead of its starts.
    pub fn template_targets(&self) -> Vec<agentrun_internal_api::models::RegisteredTemplateRef> {
        self.shared.targets.lock().templates().to_vec()
    }

    /// The remote process serves after it did not: the pulls, the fills and the lay-outs that failed
    /// meanwhile are tried now.
    pub fn remote_serves(&self) {
        self.shared.templates.retry_now();
        self.shared.engine.remote_serves();
    }

    /// The interfaces of `engine`. A standalone node signs data-plane tickets with `tickets`;
    /// a managed node passes none and serves no public route.
    pub fn new(
        engine: Engine<D>,
        settings: NodeApiSettings,
        credentials: Credentials,
        tickets: Option<TicketIssuer>,
    ) -> Result<Self> {
        if engine.settings().managed && tickets.is_some() {
            return Err(NodeApiError::invalid("a managed node signs no ticket"));
        }
        let owner = Owner::of(&engine, &settings.data_plane_address);
        // The inventory moves only with the process: its revision is the process's start.
        let inventory_revision = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |since| {
                u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
            })
            .max(1);
        if !engine.settings().managed {
            crate::profiles::restore(&engine, &settings.native());
        }
        let catalog = Arc::new(CatalogIndex::standard(1)?);
        let roster = RosterFeed::attach(engine.store());
        let placement = PlacementState::new(settings.placement);
        let actor = Arc::new(PlacementActor::new(
            engine.clone(),
            ActorSettings {
                offers_per_turn: settings.placement.workers.clamp(1, 16),
                ..settings.placement.queue
            },
        ));
        Ok(NodeApi {
            shared: Arc::new(Shared {
                actor,
                engine,
                settings,
                credentials,
                tickets,
                owner,
                publisher: StatePublisher::new(Arc::clone(&catalog)),
                catalog,
                roster,
                placement,
                streams: Arc::new(AtomicUsize::new(0)),
                inventory_revision,
                inventory_moves: crate::facts::inventory::Revision::default(),
                targets: parking_lot::Mutex::new(crate::targets::Targets::default()),
                holds: crate::mobility::HoldFlights::default(),
                prepares: crate::prepare::StartupBuilds::new(),
                sources: crate::sources::ForkSources::new(),
                startups: crate::startups::PushedStartups::new(),
                templates: crate::distribution::PushedTemplates::new(),
                tools: crate::tools_push::PushedTools::new(),
            }),
        })
    }

    /// The engine.
    pub fn engine(&self) -> &Engine<D> {
        &self.shared.engine
    }

    /// A handle on these interfaces that does not keep them alive.
    pub fn downgrade(&self) -> WeakNodeApi<D> {
        WeakNodeApi {
            shared: Arc::downgrade(&self.shared),
        }
    }

    /// Whether the node states a peer endpoint to its cell: the endpoint its handoffs' targets
    /// import closures from.
    pub fn states_peer_endpoint(&self) -> bool {
        self.shared.settings.peer_endpoint.get().is_some()
    }

    /// The peer endpoint the node states now: what its next registration carries.
    pub fn peer_endpoint(&self) -> Option<agentrun_internal_api::models::NodePeerEndpoint> {
        self.shared.settings.peer_endpoint.get()
    }

    pub(crate) fn shared(&self) -> &Shared<D> {
        &self.shared
    }

    /// The engine's placement actor, which the placement channel drives.
    pub fn placement_actor(&self) -> &Arc<PlacementActor<Engine<D>>> {
        &self.shared.actor
    }

    /// The roster the fact streams send.
    pub fn roster(&self) -> &Arc<RosterFeed> {
        &self.shared.roster
    }

    /// The control listener's router: health, the node control routes (with `/metrics` of
    /// `metrics`, which then exports the listener's event and request series too), the admin
    /// routes, and on a standalone node the public routes. Bodies are bounded at 8 MiB; every
    /// answer carries its request's ID, and every request is counted and timed.
    pub fn control_router(&self, metrics: Option<&'static Registry>) -> Router {
        if let Some(registry) = metrics {
            crate::metrics::register(registry);
        }
        let shared = Arc::clone(&self.shared);
        let mut router = Router::new()
            .merge(OperatorRoutes::health(Arc::clone(&shared)))
            .merge(OperatorRoutes::admin(Arc::clone(&shared)))
            .merge(ControlVerbs::router(Arc::clone(&shared), metrics));
        if !shared.engine.settings().managed {
            router = router.merge(PublicRoutes::router(Arc::clone(&shared)));
        }
        router
            .layer(DefaultBodyLimit::max(BODY_LIMIT))
            .layer(from_fn(request_ids))
    }

    /// The fact stream service.
    pub fn fact_service(&self) -> NodeFactsServer<FactStreamServer<D>> {
        NodeFactsServer::new(FactStreamServer::new(Arc::clone(&self.shared)))
            .max_decoding_message_size(agentrun_fact_wire::MAX_FRAME_BYTES)
            .max_encoding_message_size(agentrun_fact_wire::MAX_FRAME_BYTES)
    }

    /// The placement service.
    pub fn placement_service(&self) -> NodePlacementServer<PlacementServer<D>> {
        NodePlacementServer::new(PlacementServer::new(Arc::clone(&self.shared)))
            .max_decoding_message_size(agentrun_fact_wire::MAX_FRAME_BYTES)
            .max_encoding_message_size(agentrun_fact_wire::MAX_FRAME_BYTES)
    }

    /// The fact listener's router: the fact stream and the placement service, over HTTP/2.
    pub fn fact_router(&self) -> Router {
        Router::new()
            .route_service("/agentrun.node.v1.NodeFacts/{*method}", self.fact_service())
            .route_service(
                "/agentrun.placement.v1.NodePlacement/{*method}",
                self.placement_service(),
            )
    }
}

/// Keeps a request's valid ID or mints one (an ID that is no UUID is replaced and counted), runs
/// the request as its work, counts and times its answer's head, and answers it.
async fn request_ids(request: Request, next: Next) -> Response {
    let started = std::time::Instant::now();
    let (id, inbound) = request_id_from_header(request.headers().get(REQUEST_ID_HEADER));
    if inbound == InboundId::Replaced {
        crate::metrics::EVENTS.record_invalid_request_id();
    }
    let mut response = with_request_id(id, next.run(request)).await;
    crate::metrics::REQUESTS.record(response.status().as_u16(), started.elapsed());
    let text = id.uuid().to_string();
    if let Ok(value) = HeaderValue::from_str(&text) {
        response.headers_mut().insert(REQUEST_ID_HEADER, value);
    }
    response
}
