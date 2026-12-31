//! The node's mobility routes: the source's handoff pause, the target's inbound hold and its
//! hold of a handoff's closure.
//!
//! - A pause that carries a handoff plan is the source's handoff: the plan is kept unchanged in
//!   the archive row, and the node commits it itself (`archives:handoff`).
//! - `:hold-inbound` charges the guest's room as an offer under the migration for its ceiling,
//!   takes a place at the server of each of its live mounts and begins to fetch its toolkits'
//!   images; `:release-inbound` gives the room and the places back.
//! - `artifacts/{id}:hold` is the target's hold of the closure before the commit: it refuses a
//!   CPU template the node has not qualified and an agent wire it does not restore. The closure is
//!   imported from the holders it names, and the hold is refused where none of them gives it. A
//!   closure an import holds already is not imported again.
//! - `artifacts/{id}:prefetch` is the target's fetch of a running handoff's round from the
//!   source as its peer, at most 2 at once.

use std::sync::Arc;
use std::time::Duration;

use agentrun_domain::ProviderName;
use agentrun_error::ErrorExt as _;
use agentrun_identity::{ArtifactId, OperationId, SandboxId, SemanticDigest};
use agentrun_internal_api::models as internal;
use agentrun_launch::SandboxDemand;
use agentrun_node::{Engine, HandoffRecord, InboundNeeds, LaneKind, Mutation, ToolkitImageRef};
use agentrun_vmm_driver::Driver;
use axum::response::Response;
use http::StatusCode;
use snafu::ResultExt;

use crate::answer::json;
use crate::boundary::internal as decode;
use crate::error::{IdentitySnafu, NodeApiError, Result};
use crate::record::{beside, node_record};
use crate::server::Shared;

/// The most live mounts of one sandbox.
const MOUNTS_MAX: usize = 64;

/// The shortest replica period a start admits.
pub const MIN_REPLICA_PERIOD_SECS: u64 = 30;

/// The handoff a plan asks of this node, as the engine keeps it.
pub(crate) fn handoff_record(plan: &internal::HandoffPlan) -> Result<HandoffRecord> {
    let (running, stop_timeout_secs) = match &plan.mode {
        internal::HandoffMode::HandoffRunningMode(mode) => {
            (true, u64::from(mode.stop_timeout_secs))
        }
        internal::HandoffMode::HandoffPausedMode(_) => (false, 0),
    };
    Ok(HandoffRecord {
        plan: serde_json::to_value(plan)
            .map_err(|error| NodeApiError::invalid(format!("a handoff plan: {error}")))?,
        migration: plan.migration_id,
        running,
        stop_timeout_secs,
        stopped_at_ms: 0,
        running_deadline_ms: None,
    })
}

/// The plan an engine's handoff record keeps.
pub fn handoff_plan(record: &HandoffRecord) -> Result<internal::HandoffPlan> {
    serde_json::from_value(record.plan.clone())
        .map_err(|error| NodeApiError::invalid(format!("a kept handoff plan: {error}")))
}

/// The source's pause of a handoff: the engine stops (a running plan) or keeps (a paused one)
/// the guest and commits the handoff itself.
pub(crate) async fn handoff_pause<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    request: &internal::NodePauseRequest,
    plan: &internal::HandoffPlan,
) -> Result<Response> {
    let mutation = Mutation {
        operation_id: OperationId::from_uuid(request.mutation.operation_id),
        digest: SemanticDigest::parse(&request.mutation.operation_digest).context(
            IdentitySnafu {
                what: "operation digest",
            },
        )?,
        run: None,
    };
    let record = handoff_record(plan)?;
    let owner = shared.owner.clone();
    let view = shared
        .run(LaneKind::Mutations, move |engine| {
            let view = engine.handoff_pause(sandbox, mutation, record)?;
            node_record(&view, &owner, beside(engine, &view))
        })
        .await?;
    Ok(json(StatusCode::OK, &view))
}

/// `:hold-inbound`.
pub(crate) async fn hold_inbound<D: Driver + 'static>(
    shared: &Shared<D>,
    sandbox: SandboxId,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeInboundHoldRequest = decode(body)?;
    let demand = SandboxDemand {
        vcpus: request.resources.vcpus,
        memory_mib: request.resources.mem_mib,
        disk_mib: request.resources.disk_mib,
        // A move drops the scratch disks, and the restore here lays them again.
        scratch_mib: request.resources.scratch_mib.unwrap_or(0),
        native_network: request.egress_mode == internal::EgressMode::Native,
    };
    let mut mounts = Vec::new();
    for (provider, count) in request.mounts.iter().flatten() {
        let provider = ProviderName::parse(provider)
            .map_err(|error| NodeApiError::invalid(format!("a mount's provider: {error}")))?;
        let count = usize::try_from(*count).unwrap_or(0).min(MOUNTS_MAX);
        mounts.extend(std::iter::repeat_n(provider, count));
    }
    let needs = InboundNeeds {
        sandbox,
        size: demand,
        mounts,
        toolkits: (request.toolkit_images.iter().flatten())
            .map(|image| ToolkitImageRef {
                digest: image.digest.clone(),
                size_bytes: image.size_bytes,
                copy: image.copy.clone(),
            })
            .collect(),
    };
    let ceiling = Duration::from_secs(u64::from(request.ceiling_secs.max(1)));
    let migration = request.migration_id;
    let toolkits = needs.toolkits.clone();
    let held_before = shared
        .run(LaneKind::Mutations, move |engine| {
            if engine
                .get(sandbox)
                .is_ok_and(|view| !matches!(view.state(), agentrun_node_store::NodeState::Ended))
            {
                return Err(NodeApiError::refused(
                    agentrun_error::InternalCode::Conflict,
                    "the node holds a run of the sandbox: it is no target of its move",
                ));
            }
            Ok(engine.hold_inbound(migration, &needs, ceiling)?)
        })
        .await?;
    if !held_before && !toolkits.is_empty() {
        fetch_ahead(shared.engine.clone(), sandbox, toolkits, ceiling);
    }
    Ok(json(
        StatusCode::OK,
        &internal::NodeInboundHoldResult {
            migration_id: migration,
            held_before,
        },
    ))
}

/// Fetches the images of a sandbox that is to move here, so that its stopped guest waits for none.
/// One that cannot be had is the restore's to refuse: the source has the guest until then.
fn fetch_ahead<D: Driver + 'static>(
    engine: Engine<D>,
    sandbox: SandboxId,
    toolkits: Vec<ToolkitImageRef>,
    ceiling: Duration,
) {
    let fetching = engine.clone();
    let fetch = move || {
        let deadline = std::time::SystemTime::now() + ceiling;
        let deadline = deadline
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |at| u64::try_from(at.as_millis()).unwrap_or(u64::MAX));
        for image in &toolkits {
            if let Err(error) = fetching.hold_toolkit(image, deadline) {
                tracing::warn!(%sandbox, image = %image.digest, %error, "a toolkit image of a sandbox that moves here was not fetched ahead");
            }
        }
    };
    tokio::spawn(async move {
        if let Err(error) = engine.lanes().run(LaneKind::Background, fetch).await {
            tracing::debug!(%sandbox, %error, "no toolkit image was fetched ahead");
        }
    });
}

/// `:release-inbound`.
pub(crate) async fn release_inbound<D: Driver + 'static>(
    shared: &Shared<D>,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeInboundReleaseRequest = decode(body)?;
    let migration = request.migration_id;
    let released = shared
        .run(LaneKind::Mutations, move |engine| {
            Ok(engine.release_inbound(migration))
        })
        .await?;
    Ok(json(
        StatusCode::OK,
        &internal::NodeInboundReleaseResult { released },
    ))
}

/// The holds of a handoff's closure in flight on this node, by artifact: a hold sent again (a
/// commit the API server did not answer in time is sent again every second) waits for the one
/// that imports, then links what it installed, so one closure is fetched once.
#[derive(Debug, Default)]
pub(crate) struct HoldFlights {
    flights: parking_lot::Mutex<ahash::AHashMap<ArtifactId, Arc<tokio::sync::Mutex<()>>>>,
}

impl HoldFlights {
    /// The turn of `artifact`'s holds; every turn no hold waits for any more is forgotten.
    pub(crate) fn of(&self, artifact: ArtifactId) -> Arc<tokio::sync::Mutex<()>> {
        let mut flights = self.flights.lock();
        flights.retain(|_, turn| Arc::strong_count(turn) > 1);
        Arc::clone(flights.entry(artifact).or_default())
    }

    /// The artifacts with a turn kept.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.flights.lock().len()
    }
}

/// `artifacts/{id}:hold`: the target's hold of a handoff's closure before the commit.
pub(crate) async fn artifact_hold<D: Driver + 'static>(
    shared: &Shared<D>,
    id: &str,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeArtifactHoldRequest = decode(body)?;
    if request.held.artifact_id != id {
        return Err(NodeApiError::invalid(
            "the hold names another artifact than its path",
        ));
    }
    let own_template = shared.settings.cpu_template.clone();
    if !own_template.is_empty() && request.held.cpu_template != own_template {
        return Err(NodeApiError::refused(
            agentrun_error::InternalCode::Infeasible,
            format!(
                "the closure's CPU template {} is not qualified on this node",
                request.held.cpu_template
            ),
        ));
    }
    crate::facts::inventory::check_format(
        &crate::facts::inventory::restore_format(&shared.engine),
        &request.held.restore_format,
    )?;
    let now = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis())
            .unwrap_or(0),
    )
    .unwrap_or(u64::MAX);
    if request.deadline_at != 0 && request.deadline_at <= now {
        return Err(NodeApiError::refused(
            agentrun_error::InternalCode::Conflict,
            "the hold's deadline passed",
        ));
    }
    let artifact = agentrun_identity::ArtifactId::parse(&request.held.artifact_id)
        .context(IdentitySnafu { what: "artifact" })?;
    let flight = shared.holds.of(artifact);
    let _turn = flight.lock().await;
    let imports = imports_of(&request, artifact, now);
    let closure = imports.first().map(|import| (import.manifest, import.root));
    let already_held = shared
        .run(LaneKind::Reads, move |engine| {
            if engine.holds_artifact(&artifact) {
                return Ok(true);
            }
            match closure {
                Some((manifest, root)) => Ok(engine.holds_import(&artifact, &manifest, &root)?),
                None => Ok(false),
            }
        })
        .await?;
    // The closure comes from its holders over the peer transport, each tried in turn. Where none
    // of them gives it, the hold is refused: the guest would leave for a node that cannot run
    // it. Where none states a peer endpoint, the restore reads it from the origin.
    let (mut objects, mut bytes) = (0, 0);
    if !already_held && !imports.is_empty() {
        let imported = shared
            .run(LaneKind::Mutations, move |engine| {
                let holder = format!(
                    "{}/{}",
                    engine.identity().node_id(),
                    engine.identity().instance().uuid()
                );
                first_holder(imports.into_iter().map(|mut import| {
                    import.holder.clone_from(&holder);
                    engine.import_from_peer(&import).map_err(|error| {
                        tracing::warn!(
                            artifact = %import.artifact,
                            peer = %import.source.instance,
                            %error,
                            "the closure was not imported from a holder"
                        );
                        NodeApiError::from(error)
                    })
                }))
            })
            .await?;
        if let Some(imported) = imported {
            objects = u64::from(imported.objects);
            bytes = imported.bytes;
        }
    }
    Ok(json(
        StatusCode::OK,
        &internal::NodeArtifactHoldResult {
            artifact_id: request.held.artifact_id,
            already_held,
            objects,
            bytes,
        },
    ))
}

/// The first of `tries` that gave the closure; each is made only once the one before it failed.
/// Where none did, the refusal is the first a retry may mend, so a holder out of reach does not
/// turn another's busy answer into a final one. No try at all answers nothing.
fn first_holder<T>(tries: impl IntoIterator<Item = Result<T>>) -> Result<Option<T>> {
    let mut refusal: Option<NodeApiError> = None;
    for tried in tries {
        match tried {
            Ok(given) => return Ok(Some(given)),
            Err(error) => {
                if refusal
                    .as_ref()
                    .is_none_or(|first| !first.is_retryable() && error.is_retryable())
                {
                    refusal = Some(error);
                }
            }
        }
    }
    refusal.map_or(Ok(None), Err)
}

/// The most rounds a node fetches at once.
pub const PREFETCHES_AT_ONCE: usize = 2;

/// The longest a round's fetch runs.
pub const PREFETCH_MOST_MS: u64 = 20_000;

/// The rounds fetched now, at most [`PREFETCHES_AT_ONCE`].
static PREFETCHES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(PREFETCHES_AT_ONCE);

/// `artifacts/{id}:prefetch`: the target's fetch of a running handoff's round from the source
/// as its peer, into the hydration store, ahead of the restore. A round waits its turn behind
/// the rounds fetched now, until its deadline, and is fetched on a blocking thread of its own.
pub(crate) async fn artifact_prefetch<D: Driver + 'static>(
    shared: &Shared<D>,
    id: &str,
    body: &[u8],
) -> Result<Response> {
    let request: internal::NodeArtifactPrefetchRequest = decode(body)?;
    let artifact = ArtifactId::parse(id).context(IdentitySnafu { what: "artifact" })?;
    let now = now_ms();
    let prefetch = prefetch_of(&request, artifact, now)?;
    let left = Duration::from_millis(prefetch.deadline_unix_millis.saturating_sub(now));
    let _turn = tokio::time::timeout(left, PREFETCHES.acquire())
        .await
        .ok()
        .and_then(|turn| turn.ok())
        .ok_or_else(|| {
            NodeApiError::refused(
                agentrun_error::InternalCode::CapacityUnavailable,
                "no round's fetch came free before the deadline",
            )
        })?;
    let engine = shared.engine.clone();
    let fetched = tokio::task::spawn_blocking(move || engine.prefetch_round(&prefetch))
        .await
        .map_err(|error| {
            NodeApiError::refused(
                agentrun_error::InternalCode::Conflict,
                format!("a round's fetch ended: {error}"),
            )
        })??;
    Ok(json(
        StatusCode::OK,
        &internal::NodeArtifactPrefetchResult {
            objects: fetched.objects,
            bytes: fetched.bytes,
            fetched_bytes: fetched.fetched_bytes,
        },
    ))
}

/// The engine's fetch of a round: its chains named, its holders that state a peer endpoint,
/// until its deadline and at most 20 s.
fn prefetch_of(
    request: &internal::NodeArtifactPrefetchRequest,
    artifact: ArtifactId,
    now_ms: u64,
) -> Result<agentrun_node::RoundPrefetch> {
    let chain = |text: &str| {
        agentrun_identity::ContentDigest::parse(text)
            .map_err(|error| NodeApiError::invalid(format!("a round's chain: {error}")))
    };
    let memory_chain = chain(&request.memory_chain)?;
    let rootfs_chain = request.rootfs_chain.as_deref().map(chain).transpose()?;
    let rootfs_base = (request.rootfs_base.as_ref())
        .map(|base| {
            Ok::<_, NodeApiError>(agentrun_node::RoundBase {
                layers: base.layers,
                image: agentrun_identity::ObjectDigest::from_bytes(*chain(&base.image)?.as_bytes()),
                size: base.image_size,
            })
        })
        .transpose()?;
    let holders: Vec<_> = request.holders.iter().filter_map(named_peer).collect();
    if holders.is_empty() {
        return Err(NodeApiError::refused(
            agentrun_error::InternalCode::Infeasible,
            "no holder of the round states a peer endpoint",
        ));
    }
    if request.deadline_at <= now_ms {
        return Err(NodeApiError::refused(
            agentrun_error::InternalCode::Conflict,
            "the round's deadline passed",
        ));
    }
    Ok(agentrun_node::RoundPrefetch {
        artifact,
        memory_chain,
        rootfs_chain,
        rootfs_base,
        rootfs_drive: request.rootfs_drive,
        holders,
        deadline_unix_millis: request.deadline_at.min(now_ms + PREFETCH_MOST_MS),
    })
}

fn now_ms() -> u64 {
    u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis())
            .unwrap_or(0),
    )
    .unwrap_or(u64::MAX)
}

/// The most objects, bytes, document bytes and depth a hold's import asks.
pub const IMPORT_LIMITS: agentrun_node::subsystems::ImportLimits =
    agentrun_node::subsystems::ImportLimits {
        objects: 65_536,
        bytes: 256 << 30,
        document_bytes: 16 << 20,
        depth: 64,
    };

/// The longest an import runs.
pub const IMPORT_MOST_MS: u64 = 30 * 60 * 1_000;

/// The import of a hold's closure from each holder that states a peer endpoint, in turn: a
/// fresh attempt, until the hold's deadline and at most 30 minutes.
fn imports_of(
    request: &internal::NodeArtifactHoldRequest,
    artifact: agentrun_identity::ArtifactId,
    now_ms: u64,
) -> Vec<agentrun_node::subsystems::PeerImport> {
    let (Ok(manifest), Ok(root)) = (
        agentrun_identity::ContentDigest::parse(&request.held.manifest_digest),
        agentrun_identity::ObjectDigest::parse(&request.held.root),
    ) else {
        return Vec::new();
    };
    let deadline = match request.deadline_at {
        0 => now_ms + IMPORT_MOST_MS,
        at => at.min(now_ms + IMPORT_MOST_MS),
    };
    let sources: Vec<_> = request.held.holders.iter().filter_map(named_peer).collect();
    let sole_source = sources.len() == 1;
    sources
        .into_iter()
        .map(|source| agentrun_node::subsystems::PeerImport {
            attempt: OperationId::new_create(),
            holder: String::new(),
            artifact,
            manifest,
            root,
            source,
            sole_source,
            limits: IMPORT_LIMITS,
            deadline_unix_millis: deadline,
        })
        .collect()
}

/// The peer a holder names, where it states a peer endpoint and an address to dial.
fn named_peer(holder: &internal::PeerHolder) -> Option<agentrun_node::subsystems::NamedPeer> {
    let endpoint = &holder.endpoint_id;
    if endpoint.len() != 64
        || !endpoint
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    let addresses = holder
        .direct_addresses
        .iter()
        .filter_map(|address| address.parse().ok())
        .collect::<Vec<std::net::SocketAddr>>();
    (!addresses.is_empty()).then(|| agentrun_node::subsystems::NamedPeer {
        endpoint: endpoint.clone(),
        instance: format!(
            "{}/{}",
            holder.instance.node_id, holder.instance.instance_uid
        ),
        addresses,
    })
}

#[cfg(test)]
#[path = "mobility.test.rs"]
mod tests;
