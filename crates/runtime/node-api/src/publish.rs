//! The node's template publications: `POST /internal/v1/sandboxes/{id}:publish-template` starts
//! one publication an operation and answers it `202`; the operation's disposition answers it
//! from memory while it runs and for [`KEPT`] after it ended, then from the journal, where its
//! outcome is recorded once it ended.
//!
//! A publication runs on a thread of its own, outside the engine's lanes:
//!
//! 1. The source version's documents are read through the resolver.
//! 2. The engine cuts the sandbox's disk with its filesystems frozen, encodes its change, and
//!    builds and uploads the version's images ([`agentrun_node::Engine::publish_template`]).
//! 3. Where the order asks for a startup checkpoint of the version, a build sandbox of the
//!    template's owner boots the version (the node pulls it from the origin as any registered
//!    start does, holding it and decoding its new images), launches the version's application and
//!    waits for it to be ready. It then goes through the steps of every startup build
//!    ([`agentrun_node::Engine::capture_startup`]) and becomes the checkpoint the order names, whose
//!    first reads are recorded. Where the order asks for a checkpoint of its source
//!    (`snapshot_of: source`), the sandbox itself is captured instead, its memory and its disks in
//!    one pause, and runs on; no build sandbox boots.
//! 4. The outcome is journaled as the source sandbox's `template_publish` operation.
//!
//! A node that restarts ends the thread of a publication in flight: its operation has no
//! disposition, and the cell asks again under the same operation. What was done stands on the
//! node's disk, so the publication goes on behind its last whole step: the sandbox is cut once, an
//! object is uploaded as one copy, and a checkpoint that was sealed is not made again. A build
//! sandbox that the restart ended is booted again.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_domain::{SandboxClass, SandboxLimits};
use agentrun_identity::{ArtifactId, OperationId, SandboxId, SemanticDigest, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_node::{
    CreateRequest, Engine, Mutation, NetworkBinding, PublishTools, SnapshotRequest, StartOptions,
    StartSource, TemplateOrder,
};
use agentrun_vmm_driver::Driver;
use parking_lot::Mutex;
use snafu::ResultExt;

use crate::answer::{node_answer, request_id};
use crate::error::{NodeApiError, Result};
use crate::record::Owner;
use crate::resolve::ArtifactResolver;
use crate::start::{Registered, WorkloadStart};

/// How long an ended publication is answered from memory.
pub const KEPT: Duration = Duration::from_secs(3_600);

/// The longest a publication runs, its startup build included.
pub const PUBLICATION_BUDGET: Duration = Duration::from_secs(3_600);

/// What the boot of a build sandbox may take before its application is asked whether it is ready.
const BUILD_BUDGET: Duration = Duration::from_secs(600);

#[derive(Clone, Debug)]
struct Run {
    disposition: internal::NodeOperationDisposition,
    ended: Option<Instant>,
}

/// The publications this process started, and the tools their disk work runs.
pub struct Publications {
    tools: Arc<dyn PublishTools>,
    runs: Mutex<ahash::AHashMap<Uuid, Run>>,
}

impl std::fmt::Debug for Publications {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Publications")
            .field("runs", &self.runs.lock().len())
            .finish_non_exhaustive()
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

fn running(operation: Uuid) -> internal::NodeOperationDisposition {
    internal::NodeOperationDisposition {
        operation_id: operation,
        disposition: internal::Disposition::Indeterminate,
        phase: internal::NodeOperationPhase::Checkpointing,
        execution_id: None,
        sandbox: None,
        pause_sealed: None,
        fork_source_sealed: None,
        checkpoint_failure: None,
        error: None,
        updated_at: now_ms(),
        template_published: None,
    }
}

/// What a start of a publication is answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Started {
    /// It runs, or ran: the cell reads its disposition.
    Accepted,
}

impl Publications {
    /// The publications whose disk work `tools` runs.
    pub fn new(tools: Arc<dyn PublishTools>) -> Arc<Publications> {
        Arc::new(Publications {
            tools,
            runs: Mutex::new(ahash::AHashMap::new()),
        })
    }

    /// The disposition of `operation`, where this process holds it.
    pub fn disposition(&self, operation: Uuid) -> Option<internal::NodeOperationDisposition> {
        let mut runs = self.runs.lock();
        runs.retain(|_, run| run.ended.is_none_or(|ended| ended.elapsed() < KEPT));
        runs.get(&operation).map(|run| run.disposition.clone())
    }

    fn end(
        &self,
        operation: Uuid,
        outcome: std::result::Result<internal::NodeTemplatePublished, NodeApiError>,
    ) {
        let mut disposition = running(operation);
        match outcome {
            Ok(published) => {
                disposition.disposition = internal::Disposition::Applied;
                disposition.phase = internal::NodeOperationPhase::Applied;
                disposition.template_published = Some(published);
            }
            Err(error) => {
                disposition.disposition = internal::Disposition::NotApplied;
                disposition.phase = internal::NodeOperationPhase::Failed;
                disposition.error = Some(
                    node_answer(&error, agentrun_error::OperationKind::Other).body(request_id()),
                );
            }
        }
        disposition.updated_at = now_ms();
        self.runs.lock().insert(
            operation,
            Run {
                disposition,
                ended: Some(Instant::now()),
            },
        );
    }

    /// Takes a place for `operation`: true where it starts now, false where it runs or ran
    /// already; refused, retryable, where every place is taken.
    fn admit(&self, operation: Uuid) -> Result<bool> {
        let mut runs = self.runs.lock();
        runs.retain(|_, run| run.ended.is_none_or(|ended| ended.elapsed() < KEPT));
        if runs.contains_key(&operation) {
            return Ok(false);
        }
        let in_flight = runs.values().filter(|run| run.ended.is_none()).count();
        if in_flight >= agentrun_node::PUBLICATIONS_AT_ONCE {
            return Err(NodeApiError::refused(
                agentrun_error::InternalCode::CapacityUnavailable,
                format!(
                    "{} publications run on this node: ask again",
                    agentrun_node::PUBLICATIONS_AT_ONCE
                ),
            ));
        }
        runs.insert(
            operation,
            Run {
                disposition: running(operation),
                ended: None,
            },
        );
        Ok(true)
    }

    /// Starts the publication `request` asks of `sandbox`, or answers the one its operation
    /// started. The guest that it boots for the version is bound to `network`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start<D: Driver + 'static>(
        self: &Arc<Self>,
        engine: Engine<D>,
        resolver: Option<Arc<dyn ArtifactResolver>>,
        owner: Owner,
        sandbox: SandboxId,
        mutation: Mutation,
        request: internal::NodeTemplatePublishRequest,
        network: Option<NetworkBinding>,
    ) -> Result<Started> {
        let operation = mutation.operation_id.uuid();
        if !self.admit(operation)? {
            return Ok(Started::Accepted);
        }
        let publications = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("template-publish".to_owned())
            .spawn(move || {
                let deadline = Instant::now() + PUBLICATION_BUDGET;
                let outcome = publish(
                    &engine,
                    resolver.as_deref(),
                    publications.tools.as_ref(),
                    &owner,
                    sandbox,
                    mutation,
                    &request,
                    network,
                    deadline,
                );
                let recorded = match &outcome {
                    Ok(published) => engine.record_publication(sandbox, mutation, Ok(published)),
                    Err(NodeApiError::Engine { source, .. }) => {
                        engine.record_publication(sandbox, mutation, Err(source))
                    }
                    Err(_) => {
                        engine.forget_publication(mutation.operation_id);
                        Ok(())
                    }
                };
                if let Err(error) = recorded {
                    tracing::warn!(%sandbox, %error, "a publication's outcome was not journaled; it is answered from memory");
                }
                if let Err(error) = &outcome {
                    tracing::warn!(%sandbox, operation = %mutation.operation_id, %error, "a template publication failed");
                }
                publications.end(operation, outcome);
            });
        if let Err(error) = spawned {
            self.end(
                operation,
                Err(NodeApiError::unsupported(format!(
                    "the publication did not start: {error}"
                ))),
            );
        }
        Ok(Started::Accepted)
    }
}

fn unix_ms(deadline: Instant) -> u64 {
    let left = deadline.saturating_duration_since(Instant::now());
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        });
    now.saturating_add(u64::try_from(left.as_millis()).unwrap_or(u64::MAX))
}

fn derived(operation: OperationId, what: &str) -> Mutation {
    let uuid = Uuid::now_v7();
    Mutation {
        operation_id: OperationId::from_uuid(uuid),
        digest: SemanticDigest::of_bytes(format!("{what}:{operation}:{uuid}").as_bytes()),
        run: None,
    }
}

/// One publication, start to end.
#[allow(clippy::too_many_arguments)]
fn publish<D: Driver + 'static>(
    engine: &Engine<D>,
    resolver: Option<&dyn ArtifactResolver>,
    tools: &dyn PublishTools,
    owner: &Owner,
    sandbox: SandboxId,
    mutation: Mutation,
    request: &internal::NodeTemplatePublishRequest,
    network: Option<NetworkBinding>,
    deadline: Instant,
) -> Result<internal::NodeTemplatePublished> {
    let Some(startup) = request.startup.as_ref() else {
        return Err(NodeApiError::invalid(
            "a publication names its version and its startup checkpoint",
        ));
    };
    let source_memory = startup.snapshot_of == internal::StartupSnapshotOf::Source;
    let version = ArtifactId::parse(&startup.version_artifact_id)
        .map_err(|error| NodeApiError::invalid(format!("the version's artifact: {error}")))?;
    let checkpoint = ArtifactId::parse(&startup.snapshot_artifact_id)
        .map_err(|error| NodeApiError::invalid(format!("the startup checkpoint: {error}")))?;
    if version.tenant() != sandbox.tenant() || checkpoint.tenant() != sandbox.tenant() {
        return Err(NodeApiError::invalid(
            "a publication's version and checkpoint are its sandbox tenant's",
        ));
    }
    let resolver = resolver.ok_or_else(|| {
        NodeApiError::unsupported("a publication: this node reads no registered template")
    })?;
    let source = resolver
        .template(
            &request.source,
            &request.source.artifact_id,
            unix_ms(deadline),
        )
        .context(crate::error::ResolveSnafu {
            what: "the source version's documents",
        })?;
    let size = engine.publication_size(sandbox, mutation.operation_id)?;
    let order = TemplateOrder {
        sandbox,
        mutation,
        origin: request.origin.clone(),
        compression: request.object_compression,
        version,
        source,
        source_memory,
        deadline,
    };
    let mut published = engine.publish_template(&order, tools)?;
    // A process that ended after the seal left the whole checkpoint.
    if let Ok(descriptor) = crate::cell::sealed_descriptor(engine, owner, &checkpoint) {
        published.startup = Some(staged_under(descriptor, &mutation));
        return Ok(published);
    }
    if source_memory {
        // The version's one startup checkpoint: the source, captured once with its disks. The
        // version is of the images that the source runs over, as the checkpoint is.
        let (_, swept) = engine.snapshot_source(
            sandbox,
            SnapshotRequest {
                mutation: derived(mutation.operation_id, "publish-capture"),
                hook_timeout_ms: None,
            },
            checkpoint,
            version,
            deadline,
        )?;
        published.source_disk_swept = Some(swept);
        published.startup = Some(staged_under(
            crate::cell::sealed_descriptor(engine, owner, &checkpoint)?,
            &mutation,
        ));
        return Ok(published);
    }
    // The version as the cell will name it: the source's reference with the published root.
    let mut reference = request.source.clone();
    reference.artifact_id = version.to_string();
    reference.manifest_digest = published.manifest_digest.clone();
    reference.durable_location = Some(published.durable_location.clone());
    reference.copies = Some(published.copies.clone());
    reference.lower_manifests = Some(published.lower_manifests.clone());
    own_parts(&mut reference, startup);
    let identity = engine.identity();
    let build = SandboxId::create_attempt(
        sandbox.tenant(),
        mutation.operation_id,
        identity.instance(),
        identity.node_tag(),
    );
    let budget = build_budget(
        startup.start.as_ref(),
        deadline.saturating_duration_since(Instant::now()),
    );
    let options = StartOptions {
        network,
        ..build_options(startup.start.as_ref())?
    };
    let prime = crate::prepare::prime_of(options.start.as_ref())?;
    let work = agentrun_node::build_work(options.start.as_ref(), prime.as_ref());
    let create = CreateRequest {
        sandbox_id: build,
        placement_operation_id: None,
        target_instance: None,
        not_after_ms: None,
        budget,
        digest: SemanticDigest::of_bytes(
            format!("publish-build:{}", mutation.operation_id).as_bytes(),
        ),
        source: StartSource::Template {
            reference: version.to_string(),
        },
        size: Some(size),
        vcpus_resize: None,
        mem_resize: None,
        class: SandboxClass::LatencySensitive,
        limits: SandboxLimits::UNLIMITED,
        lifecycle: agentrun_node::build_lifecycle(budget + work),
        labels: std::collections::BTreeMap::new(),
        metadata: std::collections::BTreeMap::new(),
        disk_mib: None,
    };
    crate::control::start_workload(
        engine,
        Some(resolver),
        WorkloadStart {
            create,
            options,
            registered: Some(Registered::Template(Box::new(reference))),
            warm: None,
            closure: None,
            unbound: None,
        },
    )?;
    // As a prepare's build: its commands and hook, the settle, the trim and the shed, the capture,
    // the end of the sandbox and the record of what a first restore reads.
    engine.capture_startup(
        build,
        mutation.operation_id,
        Some(checkpoint),
        prime.as_ref(),
    )?;
    let descriptor = crate::cell::sealed_descriptor(engine, owner, &checkpoint)?;
    published.startup = Some(staged_under(descriptor, &mutation));
    Ok(published)
}

/// Puts into `reference`, a copy of the source's, what the new version does not take from its
/// source: its start's shape of the VM, its tools, and no startup checkpoint yet.
fn own_parts(
    reference: &mut internal::RegisteredTemplateRef,
    startup: &internal::NodePublishStartup,
) {
    reference.startups = Vec::new();
    reference.start_vm = agentrun_internal_api::start_vm::start_vm(startup.start.as_ref());
    if let Some(tools) = &startup.tools {
        reference.tools = Some(tools.image.clone());
        reference.kernels = tools.kernels.clone();
    }
}

/// What the build of a version with `start` may take, of the `left` of its publication: the boot,
/// and the time its application declares to become ready.
fn build_budget(start: Option<&internal::TemplateStart>, left: Duration) -> Duration {
    let readiness = start.map_or(0, |start| u64::from(start.readiness.timeout_secs));
    BUILD_BUDGET
        .saturating_add(Duration::from_secs(readiness))
        .min(left)
}

/// The build's options: the version's own `start`, whose application the checkpoint holds running,
/// and the role a restart's inventory ends.
fn build_options(start: Option<&internal::TemplateStart>) -> Result<StartOptions> {
    Ok(StartOptions {
        start: crate::start::start_of(start)?,
        role: Some(agentrun_node_store::SandboxRole::Build),
        ..StartOptions::default()
    })
}

/// The startup checkpoint's descriptor as the cell seals it: the store staged the artifact under
/// the publication's operation, and the capture journaled one of its own, which no seal of the
/// artifact names.
fn staged_under(
    mut descriptor: internal::SealedArtifactDescriptor,
    publication: &Mutation,
) -> internal::SealedArtifactDescriptor {
    descriptor.operation_id = publication.operation_id.uuid();
    descriptor
}

#[cfg(test)]
#[path = "publish.test.rs"]
mod tests;
