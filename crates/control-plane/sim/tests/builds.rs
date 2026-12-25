//! The production coordinator of template publications, startup builds and toolkit builds over the
//! store's own logic. Its nodes refuse and fail works, forget them as their processes restart,
//! come back as another instance, lose requests and answers, fall silent; the store fails and loses
//! answers; the worker dies and another goes on. Whatever happens, every operation ends, and how
//! it ended is true of what the store holds: a publication that failed left no version, and one
//! that completed made one version that names only what its node stored.
//!
//! `AGENTRUN_TEST_SEEDS=0..2000` runs other seeds than the usual ones.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod coordinator;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::{Frozen, Manifest, test_support};
use agentrun_cp_admin::nodes::{EncodedPush, NodeApi, NodeTarget};
use agentrun_cp_admin::reconcile::internal_error;
use agentrun_cp_admin::{CallError, CallResult};
use agentrun_cp_sim::rng::SimRng;
use agentrun_cp_sim::store::{SimStore, StoreFaults};
use agentrun_cp_sim::time::SimClock;
use agentrun_cp_store::backend::Access;
use agentrun_cp_store::logic::{artifacts, templates, toolkits};
use agentrun_identity::{ArtifactId, ArtifactPurpose, OperationId, TenantId, Uuid};
use agentrun_internal_api::models::*;
use agentrun_internal_api::seal::SealKeys;
use coordinator::{CALL_TIMEOUT, Cell, NODES, TENANT, digest, no_such, node, seeds, uuid};
use parking_lot::Mutex;

/// The operations of a run: publications, then startup builds of one version, then toolkits.
const PUBLICATIONS: u128 = 3;
const BUILDS: u128 = 2;
const TOOLKITS: u128 = 2;
const OPERATIONS: u128 = PUBLICATIONS + BUILDS + TOOLKITS;
/// How long an operation may take, as the API server asks it.
const LIFETIME_MS: i64 = 1_800_000;
/// How long a node goes on with a toolkit's build.
const TOOLKIT_DEADLINE_MS: i64 = 300_000;
/// The publications that a node runs at once.
const AT_ONCE: usize = 2;

const RELEASE: &str = "tools-1";
/// The key that signs for the source of a toolkit, which no record may show.
const SECRET: &str = "s3cr3t";
const SEAL_KEY: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

/// What goes wrong in a run, in parts per million of the calls or the works it is about.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    lost_request: u32,
    lost_reply: u32,
    /// A work fails at its node.
    work: u32,
    /// The upload of a checkpoint fails.
    upload: u32,
    store: StoreFaults,
    /// Nodes that say nothing for a while.
    silences: usize,
    /// Processes of nodes that start again and know nothing of what was under way.
    restarts: usize,
    /// Hosts that start again: the node comes back as another instance.
    resets: usize,
    /// Workers that die.
    deaths: usize,
}

impl Faults {
    fn all() -> Self {
        Faults {
            lost_request: 50_000,
            lost_reply: 50_000,
            work: 100_000,
            upload: 100_000,
            store: StoreFaults {
                error_ppm: 20_000,
                lost_reply_ppm: 20_000,
                ..StoreFaults::default()
            },
            silences: 2,
            restarts: 3,
            resets: 1,
            deaths: 4,
        }
    }
}

/// A work of a node: a publication, a startup build, a toolkit's build or an upload.
#[derive(Clone, Debug)]
struct Work {
    node: String,
    until: i64,
    fails: bool,
    /// Which try of the node this is: what it makes is of this try alone.
    attempt: u64,
}

/// How often each thing happened that a run is for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Seen {
    lost: u64,
    silent: u64,
    busy: u64,
    failed: u64,
    forgotten: u64,
    reset: u64,
    sent_again: u64,
    completed: u64,
    ended_failed: u64,
}

impl Seen {
    fn add(&mut self, other: &Seen) {
        self.lost += other.lost;
        self.silent += other.silent;
        self.busy += other.busy;
        self.failed += other.failed;
        self.forgotten += other.forgotten;
        self.reset += other.reset;
        self.sent_again += other.sent_again;
        self.completed += other.completed;
        self.ended_failed += other.ended_failed;
    }
}

/// What the nodes of the cell hold.
struct World {
    clock: SimClock,
    rng: SimRng,
    faults: Faults,
    /// The publications and startup builds: under way in a node's memory, ended in its journal.
    works: BTreeMap<Uuid, Work>,
    /// The builds of toolkits, which a node keeps in its memory alone.
    toolkits: BTreeMap<Uuid, Work>,
    uploads: BTreeMap<String, Work>,
    attempts: u64,
    /// The copies of objects that the nodes stored.
    stored: BTreeSet<(String, String)>,
    silent: Vec<(String, Range<i64>)>,
    restarts: Vec<(i64, String)>,
    /// The hosts to start again, with when; and those that did, with the instance that is gone.
    resets: Vec<(i64, usize)>,
    gone: BTreeSet<Uuid>,
    store: SimStore,
    seen: Seen,
}

impl World {
    fn now(&self) -> i64 {
        self.clock.now_i64()
    }

    fn is_silent(&self, node: &NodeTarget) -> bool {
        let now = self.now();
        let mut silences = self.silent.iter();
        self.gone.contains(&node.instance_uid)
            || silences.any(|(name, when)| *name == node.node_id && when.contains(&now))
    }

    fn work(&mut self, node: &str, longest_ms: u64, fails_ppm: u32) -> Work {
        self.attempts += 1;
        let work = Work {
            node: node.to_owned(),
            until: self.now() + self.rng.between(50, longest_ms) as i64,
            fails: self.rng.chance(fails_ppm),
            attempt: self.attempts,
        };
        self.seen.failed += u64::from(work.fails);
        work
    }

    /// Starts the processes and the hosts again whose time came.
    fn settle(&mut self) {
        let now = self.now();
        let (due, later) = std::mem::take(&mut self.restarts)
            .into_iter()
            .partition(|(at, _)| *at <= now);
        self.restarts = later;
        let due: Vec<(i64, String)> = due;
        for (at, node) in due {
            let before = self.works.len() + self.toolkits.len();
            self.works.retain(|_, w| w.node != node || w.until <= at);
            self.toolkits.retain(|_, w| w.node != node);
            self.seen.forgotten += (before - self.works.len() - self.toolkits.len()) as u64;
        }
        let (due, later) = std::mem::take(&mut self.resets)
            .into_iter()
            .partition(|(at, _)| *at <= now);
        self.resets = later;
        let due: Vec<(i64, usize)> = due;
        for (_, n) in due {
            let mut again = node(n);
            self.gone.insert(again.instance.instance_uid);
            again.instance.instance_uid = uuid(200 + n as u128);
            self.store
                .direct(Access::Write, &|tx| {
                    agentrun_cp_store::logic::nodes::register(tx, &again)
                })
                .unwrap();
            self.seen.reset += 1;
        }
    }

    /// Takes a publication or a startup build, or says that the node has its hands full.
    fn start(&mut self, node: &str, operation: Uuid, longest_ms: u64) -> CallResult<()> {
        if self.works.contains_key(&operation) {
            return Ok(());
        }
        let now = self.now();
        let running = |w: &&Work| w.node == node && w.until > now;
        if self.works.values().filter(running).count() >= AT_ONCE {
            self.seen.busy += 1;
            let code = InternalErrorCode::CapacityUnavailable;
            return Err(CallError::refused("start a work", 503, code, "at its most"));
        }
        let work = self.work(node, longest_ms, self.faults.work);
        self.works.insert(operation, work);
        Ok(())
    }

    /// The image of a try, each object of which its node stored.
    fn image(&mut self, seed: &str) -> NodeTemplatePublished {
        let images = test_support::overlay(seed);
        let blobs = [&images.root, &images.layer];
        let copies: Vec<ObjectCopyRef> = blobs
            .into_iter()
            .flat_map(|m| m.document().blobs.iter())
            .map(|blob| new_copy(blob.digest.to_string()))
            .collect();
        for copy in &copies {
            self.stored.insert((copy.name.clone(), copy.copy.clone()));
        }
        let chain = images.root.document().blobs.iter();
        let chain = chain
            .filter(|b| b.name == agentrun_artifact_format::CHAIN_BLOB)
            .map(|b| b.digest.to_string())
            .next()
            .unwrap();
        NodeTemplatePublished {
            manifest_digest: images.root.digest().to_string(),
            manifest: fields(&images.root),
            lower_manifests: vec![fields(&images.layer)],
            durable_location: format!("origin://o1/objects/{chain}.{COPY}"),
            copies,
            virtual_size: 1 << 30,
            tools_drive_digest: Some(tools_digest()),
            ..NodeTemplatePublished::default()
        }
    }

    fn disposition(
        &mut self,
        node: &NodeTarget,
        operation: Uuid,
    ) -> CallResult<NodeOperationDisposition> {
        let Some(work) = self.works.get(&operation).cloned() else {
            let code = InternalErrorCode::NotFound;
            let what = "read a disposition";
            return Err(CallError::refused(what, 404, code, "no such operation"));
        };
        assert_eq!(
            work.node, node.node_id,
            "the plan of an operation names one node"
        );
        let mut answer = NodeOperationDisposition {
            operation_id: operation,
            disposition: Disposition::Indeterminate,
            phase: NodeOperationPhase::Checkpointing,
            ..NodeOperationDisposition::default()
        };
        if work.until > self.now() {
            return Ok(answer);
        }
        if work.fails {
            answer.disposition = Disposition::NotApplied;
            answer.phase = NodeOperationPhase::Failed;
            let code = InternalErrorCode::NotCapturable;
            answer.error = Some(internal_error(code, "its disk is full", false));
            return Ok(answer);
        }
        answer.disposition = Disposition::Applied;
        answer.phase = NodeOperationPhase::Applied;
        let published = (1..=PUBLICATIONS).any(|n| uuid(n) == operation);
        let artifact = SealedArtifactDescriptor {
            artifact_id: checkpoint(operation),
            tenant_id: TENANT.to_owned(),
            compatibility_fingerprint: "fp".to_owned(),
            cpu_template: "t1".to_owned(),
            agent_wire: "1.0".to_owned(),
            boot_fingerprint: digest(1),
            origin: NodeInstanceKey {
                node_id: node.node_id.clone(),
                instance_uid: node.instance_uid,
            },
            operation_id: operation,
            ..SealedArtifactDescriptor::default()
        };
        if published {
            let mut image = self.image(&format!("{operation}-{}", work.attempt));
            image.startup = Some(artifact);
            answer.template_published = Some(image);
        } else {
            answer.pause_sealed = Some(NodePauseSealed {
                artifact,
                ..NodePauseSealed::default()
            });
        }
        Ok(answer)
    }

    fn upload(
        &mut self,
        node: &str,
        artifact: &str,
        asked: &NodePublicationRequest,
    ) -> CallResult<NodePublicationStatus> {
        if !self.uploads.contains_key(artifact) {
            let work = self.work(node, 60_000, self.faults.upload);
            self.uploads.insert(artifact.to_owned(), work);
        }
        let work = self.uploads[artifact].clone();
        let mut status = NodePublicationStatus {
            artifact_id: artifact.to_owned(),
            operation_id: asked.operation_id,
            fence: asked.fence,
            phase: NodePublicationPhase::Uploading,
            ..NodePublicationStatus::default()
        };
        if work.until > self.now() {
            return Ok(status);
        }
        if work.fails {
            status.phase = NodePublicationPhase::Failed;
            return Ok(status);
        }
        let memory = digest(1_000 + work.attempt);
        let manifest = ArtifactManifest {
            version: 1,
            artifact_id: artifact.to_owned(),
            kind: ArtifactKind::Snapshot,
            tenant_id: TENANT.to_owned(),
            parent: None,
            blobs: vec![ArtifactBlob {
                name: "state".to_owned(),
                digest: memory.trim_start_matches("sha256:").to_owned(),
                size: 4096,
                media_type: "application/octet-stream".to_owned(),
            }],
        };
        self.stored.insert((memory.clone(), COPY.to_owned()));
        status.phase = NodePublicationPhase::Published;
        status.manifest_digest = Some(artifacts::manifest_digest(&manifest).unwrap());
        status.manifest = Some(manifest);
        status.durable_location = Some(format!("origin://o1/roots/{}.{COPY}", digest(3)));
        status.object_digests = vec![memory.clone()];
        status.copies = Some(vec![new_copy(memory)]);
        status.object_count = Some(1);
        (status.vcpus, status.mem_mib, status.disk_mib) = (Some(1), Some(512), Some(1024));
        Ok(status)
    }

    fn toolkit(&mut self, operation: Uuid) -> CallResult<NodeToolkitBuild> {
        let Some(work) = self.toolkits.get(&operation).cloned() else {
            let code = InternalErrorCode::NotFound;
            let what = "read a toolkit build";
            return Err(CallError::refused(what, 404, code, "no such build"));
        };
        let mut answer = NodeToolkitBuild {
            operation_id: operation,
            state: NodeToolkitBuildState::Building,
            ..NodeToolkitBuild::default()
        };
        if work.until > self.now() {
            return Ok(answer);
        }
        if work.fails {
            answer.state = NodeToolkitBuildState::Failed;
            answer.error = Some("its source is no archive".to_owned());
            return Ok(answer);
        }
        let image = digest(2_000 + work.attempt);
        self.stored.insert((image.clone(), COPY.to_owned()));
        answer.state = NodeToolkitBuildState::Ready;
        answer.origin_id = Some("o1".to_owned());
        answer.origin = Some(format!("objects/{image}.{COPY}"));
        answer.digest = Some(image);
        answer.size_bytes = Some(4096);
        Ok(answer)
    }

    fn build_toolkit(
        &mut self,
        node: &str,
        asked: &NodeToolkitBuildRequest,
    ) -> CallResult<NodeToolkitBuild> {
        assert_eq!(
            asked.source.secret_access_key.as_deref(),
            Some(SECRET),
            "a node is sent the source with what signs for it"
        );
        let operation = asked.operation_id;
        if !self.toolkits.contains_key(&operation) {
            let work = self.work(node, 90_000, self.faults.work);
            self.toolkits.insert(operation, work);
        }
        self.toolkit(operation)
    }
}

/// The name of an uploaded copy.
const COPY: &str = "01900000000070008000000000000001";

fn new_copy(name: String) -> ObjectCopyRef {
    ObjectCopyRef {
        name,
        copy: COPY.to_owned(),
        new: Some(true),
    }
}

/// A frozen manifest as an answer carries it.
fn fields(manifest: &Frozen<Manifest>) -> HashMap<String, serde_json::Value> {
    serde_json::from_value(test_support::json(manifest)).unwrap()
}

fn tools_digest() -> String {
    digest(0x70)
}

/// The cell's nodes, each call of which takes a while and may be lost on either way.
#[derive(Clone)]
struct Nodes(Arc<Mutex<World>>);

impl Nodes {
    async fn call<T>(
        &self,
        node: &NodeTarget,
        act: impl FnOnce(&mut World) -> CallResult<T>,
    ) -> CallResult<T> {
        let (request, reply, wait) = {
            let world = &mut *self.0.lock();
            let faults = world.faults;
            (
                world.rng.chance(faults.lost_request),
                world.rng.chance(faults.lost_reply),
                Duration::from_millis(world.rng.between(1, 30)),
            )
        };
        tokio::time::sleep(wait).await;
        let answer = {
            let world = &mut *self.0.lock();
            world.settle();
            let silent = world.is_silent(node);
            world.seen.lost += u64::from(request || reply);
            world.seen.silent += u64::from(silent);
            (!request && !silent).then(|| act(world))
        };
        match answer {
            Some(answer) if !reply => answer,
            _ => {
                tokio::time::sleep(CALL_TIMEOUT).await;
                Err(CallError::transport("call a node", "it did not answer"))
            }
        }
    }
}

fn accepted(operation: Uuid) -> NodeOperationAccepted {
    NodeOperationAccepted {
        operation_id: operation,
        disposition_url: String::new(),
        current_phase: NodeOperationPhase::Checkpointing,
    }
}

impl NodeApi for Nodes {
    async fn push_targets(
        &self,
        _node: &NodeTarget,
        _push: &EncodedPush,
    ) -> CallResult<TemplateTargetAck> {
        no_such("push the template targets")
    }

    async fn restore_status(
        &self,
        _node: &NodeTarget,
        _sandbox: &str,
        _attempt: &NodeRestoreAttempt,
    ) -> CallResult<NodeRestoreStatus> {
        no_such("read a restore's status")
    }

    async fn fence_restore(
        &self,
        _node: &NodeTarget,
        _sandbox: &str,
        _fence: &NodeRestoreFence,
    ) -> CallResult<NodeRestoreFenceAnswer> {
        no_such("fence a restore")
    }

    async fn release_artifact(
        &self,
        _node: &NodeTarget,
        _artifact: &str,
        _request: &NodeArtifactReleaseRequest,
    ) -> CallResult<NodeArtifactReleaseResult> {
        no_such("release an artifact")
    }

    async fn cancel_create(
        &self,
        _node: &NodeTarget,
        _sandbox: &str,
        _request: &NodeCancelCreateRequest,
    ) -> CallResult<NodeCancelCreateAnswer> {
        no_such("cancel a create")
    }

    async fn fork_source(
        &self,
        _node: &NodeTarget,
        _sandbox: &str,
        _request: &NodeForkSourceRequest,
    ) -> CallResult<NodeOperationAccepted> {
        no_such("capture a fork's source")
    }

    async fn prepare_startup(
        &self,
        node: &NodeTarget,
        request: &NodeTemplatePrepareRequest,
    ) -> CallResult<NodeOperationAccepted> {
        let operation = request.mutation.operation_id;
        self.call(node, |world| {
            world.start(&node.node_id, operation, 60_000)?;
            Ok(accepted(operation))
        })
        .await
    }

    async fn publish_template(
        &self,
        node: &NodeTarget,
        _sandbox: &str,
        request: &NodeTemplatePublishRequest,
    ) -> CallResult<NodeOperationAccepted> {
        let operation = request.mutation.operation_id;
        self.call(node, |world| {
            world.start(&node.node_id, operation, 120_000)?;
            Ok(accepted(operation))
        })
        .await
    }

    async fn disposition(
        &self,
        node: &NodeTarget,
        operation: Uuid,
    ) -> CallResult<NodeOperationDisposition> {
        self.call(node, |world| world.disposition(node, operation))
            .await
    }

    async fn materialize(
        &self,
        _node: &NodeTarget,
        _request: &NodeMaterializeRequest,
    ) -> CallResult<NodeMaterializeResult> {
        no_such("start a child")
    }

    async fn start_publication(
        &self,
        node: &NodeTarget,
        artifact: &str,
        request: &NodePublicationRequest,
    ) -> CallResult<NodePublicationStatus> {
        self.call(node, |world| world.upload(&node.node_id, artifact, request))
            .await
    }

    async fn publication(
        &self,
        _node: &NodeTarget,
        _artifact: &str,
    ) -> CallResult<NodePublicationStatus> {
        no_such("read a publication")
    }

    async fn toolkit_build(
        &self,
        node: &NodeTarget,
        operation: Uuid,
    ) -> CallResult<NodeToolkitBuild> {
        self.call(node, |world| world.toolkit(operation)).await
    }

    async fn send_toolkit_build(
        &self,
        node: &NodeTarget,
        request: &NodeToolkitBuildRequest,
    ) -> CallResult<NodeToolkitBuild> {
        self.call(node, |world| {
            world.seen.sent_again += 1;
            world.build_toolkit(&node.node_id, request)
        })
        .await
    }
}

fn artifact(operation: Uuid, purpose: ArtifactPurpose) -> String {
    let tenant = TenantId::parse(TENANT).unwrap();
    let operation = OperationId::from_uuid(operation);
    ArtifactId::of_operation(false, tenant, operation, purpose).to_string()
}

/// The checkpoint that a publication or a startup build makes.
fn checkpoint(operation: Uuid) -> String {
    artifact(operation, ArtifactPurpose::TemplatePublishStartup)
}

fn version(operation: Uuid) -> String {
    artifact(operation, ArtifactPurpose::TemplatePublish)
}

fn toolkit(operation: Uuid) -> String {
    artifact(operation, ArtifactPurpose::Toolkit)
}

/// The version that the published sandboxes booted, and that the startup builds boot.
fn base() -> String {
    version(uuid(900))
}

fn base_ref() -> RegisteredTemplateRef {
    let runtime = serde_json::json!({
        "platform": {"os": "linux", "architecture": "x86_64"},
        "boot": {"kind": "linux_kernel"}
    });
    RegisteredTemplateRef {
        runtime: serde_json::from_value(runtime).unwrap(),
        artifact_id: base(),
        manifest_digest: digest(5),
        origin: "o1".to_owned(),
        ..RegisteredTemplateRef::default()
    }
}

/// Prepares the cell: its tenant, its tools and the version that everything starts from.
fn furnish(store: &SimStore) {
    store
        .register_tenant("tenant-cell", TenantId::parse(TENANT).unwrap())
        .unwrap();
    for n in 0..NODES {
        store.register_node(&node(n)).unwrap();
    }
    let release = serde_json::from_value(serde_json::json!({"images": [{
        "system": "linux", "architecture": "x86_64", "flavor": "plain",
        "digest": tools_digest(), "size_bytes": 1024, "format": "tools-erofs", "agent_wire": "1.0"
    }]}))
    .unwrap();
    let layer = digest(6);
    let registration = StoreTemplateRegistration {
        runtime: base_ref().runtime,
        artifact_id: base(),
        owner: TENANT.to_owned(),
        name: "base".to_owned(),
        created_by: "operator".to_owned(),
        backend: NodeBackend::Simulated,
        manifest_digest: digest(5),
        origin: "o1".to_owned(),
        durable_location: format!("origin://o1/objects/{layer}.{COPY}"),
        object_digests: vec![layer.clone()],
        copies: vec![new_copy(layer)],
        virtual_size: 1024,
        ..StoreTemplateRegistration::default()
    };
    store
        .direct(Access::Write, &|tx| {
            toolkits::stage(tx, RELEASE, &release)?;
            toolkits::activate(tx, RELEASE)?;
            templates::register(tx, &registration).map(drop)
        })
        .unwrap();
}

/// The operation `n`, with the plan that its API server records. A toolkit's build is also the
/// request that the node is sent.
fn ask(n: u128, now: i64, rng: &mut SimRng, seal: &SealKeys) -> OperationCreateRequest {
    let id = uuid(n);
    let at = node(rng.below(NODES as u64) as usize).instance;
    let mutation = NodeMutationRequest {
        operation_id: id,
        tenant_id: TENANT.to_owned(),
        ..NodeMutationRequest::default()
    };
    let mut plan = CoordinatorPlan {
        accepted_at: now as u64,
        ..CoordinatorPlan::default()
    };
    let mut asked = OperationCreateRequest {
        operation_id: id,
        tenant_id: TENANT.to_owned(),
        idempotency_key: format!("key-{n}"),
        request_digest: digest(n as u64),
        requested_completion: RequestedCompletion::ArtifactReady,
        deadline: now + LIFETIME_MS,
        ..OperationCreateRequest::default()
    };
    let mut stage = ArtifactStageRequest {
        artifact_id: checkpoint(id),
        tenant_id: TENANT.to_owned(),
        created_by: TENANT.to_owned(),
        kind: ArtifactKind::Snapshot,
        operation_id: id,
        ..ArtifactStageRequest::default()
    };
    if n <= PUBLICATIONS {
        let sandbox = format!("ar1-{TENANT}-{n:025}-tagaaaaa");
        asked.kind = OperationKind::TemplatePublish;
        asked.requested_completion = RequestedCompletion::TemplateRegistered;
        asked.sandbox_id = Some(sandbox.clone());
        plan.source_node = Some(at);
        plan.template_publish = Some(TemplatePublishPlan {
            request: NodeTemplatePublishRequest {
                mutation,
                sandbox_id: sandbox,
                origin: "o1".to_owned(),
                source: base_ref(),
                startup: Some(NodePublishStartup {
                    snapshot_artifact_id: checkpoint(id),
                    version_artifact_id: version(id),
                    tools: Some(TemplateTools {
                        release: RELEASE.to_owned(),
                        ..TemplateTools::default()
                    }),
                    ..NodePublishStartup::default()
                }),
                ..NodeTemplatePublishRequest::default()
            },
            backend: NodeBackend::Simulated,
            name: if n == 1 { "svc" } else { "app" }.to_owned(),
            artifact_id: version(id),
            startup: Some(PublishedStartupPlan {
                snapshot_artifact_id: checkpoint(id),
                vcpus: 1,
                mem_mib: 512,
                ..PublishedStartupPlan::default()
            }),
            ..TemplatePublishPlan::default()
        });
    } else if n <= PUBLICATIONS + BUILDS {
        asked.kind = OperationKind::TemplatePrepare;
        plan.target_node = Some(at);
        let mut request = NodeTemplatePrepareRequest {
            mutation,
            artifact_id: checkpoint(id),
            sandbox_id: format!("ar1-{TENANT}-{n:025}-tagaaaaa"),
            ..NodeTemplatePrepareRequest::default()
        };
        (request.resources.vcpus, request.resources.mem_mib) = (1, 512);
        request.workload.start = NodeStart::NodeBootRegistered(NodeBootRegistered {
            registered: RegisteredTemplateRef {
                tools: Some(ToolsImage {
                    digest: tools_digest(),
                    ..ToolsImage::default()
                }),
                ..base_ref()
            },
            ..NodeBootRegistered::default()
        });
        plan.template_prepare_request = Some(request);
    } else {
        asked.kind = OperationKind::ToolkitBuild;
        plan.target_node = Some(at);
        let recorded = NodeToolkitBuildRequest {
            operation_id: id,
            toolkit: toolkit(id),
            tenant_id: TENANT.to_owned(),
            source: NodeToolkitSource {
                url: "https://files.example.com/tools.tar".to_owned(),
                ..NodeToolkitSource::default()
            },
            deadline_ms: (now + TOOLKIT_DEADLINE_MS) as u64,
            ..NodeToolkitBuildRequest::default()
        };
        let sealed_source = seal.seal(&with_secret(&recorded)).unwrap();
        assert!(sealed_source.is_some());
        plan.toolkit_build = Some(ToolkitBuildPlan {
            request: recorded,
            sealed_source,
        });
        stage.artifact_id = toolkit(id);
        stage.kind = ArtifactKind::Toolkit;
        stage.toolkit = Some(ToolkitStage::default());
    }
    asked.coordinator_plan = Some(plan);
    asked.artifact_stage = Some(stage);
    asked
}

/// The build as its node is sent it.
fn with_secret(recorded: &NodeToolkitBuildRequest) -> NodeToolkitBuildRequest {
    let mut sent = recorded.clone();
    sent.source.access_key_id = Some("key".to_owned());
    sent.source.secret_access_key = Some(SECRET.to_owned());
    sent
}

/// The versions that the cell holds of an artifact: what a create by its ID would find.
fn version_of(cell: &Cell<Nodes>, artifact: &str) -> Option<StoreTemplateRecord> {
    let read =
        |tx: &mut dyn agentrun_cp_store::backend::Tx| templates::by_artifact(tx, TENANT, artifact);
    cell.store.direct(Access::Read, &read).ok()
}

fn artifact_of(cell: &Cell<Nodes>, artifact: &str) -> Option<InternalArtifactRecord> {
    let read =
        |tx: &mut dyn agentrun_cp_store::backend::Tx| artifacts::read(tx, artifact, None, true);
    cell.store.direct(Access::Read, &read).ok()
}

/// Checks that a checkpoint is one that a guest starts from: ready, and all of it stored.
fn check_checkpoint(cell: &Cell<Nodes>, world: &World, id: &str, why: &str) {
    let record = artifact_of(cell, id).unwrap_or_else(|| panic!("{id} is not held: {why}"));
    assert_eq!(record.state, ArtifactState::Ready, "{why}");
    for object in &record.object_digests {
        let held = world.stored.iter().any(|(name, _)| name == object);
        assert!(held, "nobody stored {object} of {id}: {why}");
    }
}

/// Checks how each operation ended against what the store and the nodes hold.
fn check(cell: &Cell<Nodes>) {
    cell.check_steps();
    let world = &*cell.nodes.0.lock();
    let mut numbers = BTreeSet::new();
    let mut built = BTreeSet::new();
    let begun = version_of(cell, &base()).unwrap();
    let starts: BTreeSet<&str> = begun
        .startups
        .iter()
        .map(|s| s.artifact_id.as_str())
        .collect();
    for (view, n) in cell.views().into_iter().zip(1..) {
        let why = format!("{view:#?}");
        let id = view.operation_id;
        let completed = view.status == OperationStatus::Completed;
        assert_eq!(view.error.is_some(), !completed, "{why}");
        let staged = view.artifact_stage.as_ref().unwrap();
        let held = artifact_of(cell, &staged.artifact_id);
        if n <= PUBLICATIONS {
            let made = version_of(cell, &version(id));
            if !completed {
                assert!(made.is_none(), "it failed, and made {made:#?}: {why}");
            } else {
                let made = made.unwrap_or_else(|| panic!("it made no version: {why}"));
                let told = &view.result.as_ref().unwrap()["template"];
                assert_eq!(told["artifact_id"], made.artifact_id, "{why}");
                assert_eq!(told["version"], made.version, "{why}");
                assert!(numbers.insert((made.name.clone(), made.version)), "{why}");
                let started: Vec<&String> = made.startups.iter().map(|s| &s.artifact_id).collect();
                assert_eq!(started, [&checkpoint(id)], "{why}");
                check_checkpoint(cell, world, &checkpoint(id), &why);
                let image = artifact_of(cell, &version(id)).unwrap();
                assert!(!image.object_digests.is_empty(), "{why}");
                for object in &image.object_digests {
                    let stored = world.stored.contains(&(object.clone(), COPY.to_owned()));
                    assert!(stored, "nobody stored {object}: {why}");
                }
            }
        } else if n <= PUBLICATIONS + BUILDS {
            if completed {
                built.insert(checkpoint(id));
            } else {
                let kept = starts.contains(checkpoint(id).as_str());
                assert!(!kept, "it failed, and guests start from it: {why}");
            }
        } else {
            let record = held.as_ref().unwrap_or_else(|| panic!("no toolkit: {why}"));
            let kept = record.toolkit.as_ref().unwrap();
            let plan = view.coordinator_plan.as_ref().unwrap();
            let build = plan.toolkit_build.as_ref().unwrap();
            assert!(build.sealed_source.is_none(), "a source outlives its build");
            if completed {
                let image = kept.digest.clone().unwrap();
                let stored = world.stored.contains(&(image.clone(), COPY.to_owned()));
                assert!(stored, "nobody stored {image}: {why}");
                assert_eq!(record.state, ArtifactState::Ready, "{why}");
            } else {
                assert!(kept.digest.is_none() && kept.error.is_some(), "{why}");
            }
            continue;
        }
        if !completed {
            let gone = held
                .is_none_or(|a| matches!(a.state, ArtifactState::Deleting | ArtifactState::Purged));
            assert!(gone, "a failed operation left its checkpoint: {why}");
        }
    }
    // A later build of the same class takes the place of an earlier one.
    assert_eq!(starts.is_empty(), built.is_empty(), "{begun:#?}, {built:?}");
    for id in &starts {
        assert!(built.contains(*id), "{begun:#?}, {built:?}");
        check_checkpoint(cell, world, id, "it starts guests of the base");
    }
}

/// One seed's run; answers what happened in it and how long each operation took.
fn run(seed: u64, faults: Faults) -> (Seen, Vec<i64>) {
    let clock = SimClock::new();
    let mut rng = SimRng::new(seed);
    let store = SimStore::open(clock.clone(), rng.fork(1)).unwrap();
    furnish(&store);
    let now = clock.now_i64();
    let seal = SealKeys::parse(SEAL_KEY).unwrap();
    let mut world = World {
        clock: clock.clone(),
        rng: rng.fork(2),
        faults,
        works: BTreeMap::new(),
        toolkits: BTreeMap::new(),
        uploads: BTreeMap::new(),
        attempts: 0,
        stored: BTreeSet::new(),
        silent: Vec::new(),
        restarts: Vec::new(),
        resets: Vec::new(),
        gone: BTreeSet::new(),
        store: store.clone(),
        seen: Seen::default(),
    };
    let mut due = Vec::new();
    for n in 1..=OPERATIONS {
        let at = now + rng.below(30_000) as i64;
        due.push((at, ask(n, at, &mut rng, &seal)));
    }
    due.sort_by_key(|(at, _)| -at);
    let name = |rng: &mut SimRng| node(rng.below(NODES as u64) as usize).instance.node_id;
    for _ in 0..faults.silences {
        let from = now + rng.below(120_000) as i64;
        let longest = if rng.chance(300_000) { 900_000 } else { 60_000 };
        let until = from + rng.between(1_000, longest) as i64;
        world.silent.push((name(&mut rng), from..until));
    }
    for _ in 0..faults.restarts {
        let at = now + rng.below(180_000) as i64;
        world.restarts.push((at, name(&mut rng)));
    }
    for _ in 0..faults.resets {
        let at = now + rng.below(240_000) as i64;
        world.resets.push((at, rng.below(NODES as u64) as usize));
    }
    store.set_faults(faults.store);
    let mut cell = Cell {
        clock,
        store,
        nodes: Nodes(Arc::new(Mutex::new(world))),
        operations: OPERATIONS,
        due,
        seal,
    };
    cell.run(faults.deaths, || {
        (rng.between(200, 60_000) as i64, rng.below(20_000))
    });
    check(&cell);
    let views = cell.views();
    let took = views.iter().map(|v| v.updated_at - v.created_at).collect();
    let mut seen = cell.nodes.0.lock().seen.clone();
    let completed = views
        .iter()
        .filter(|v| v.status == OperationStatus::Completed);
    seen.completed = completed.count() as u64;
    seen.ended_failed = views.len() as u64 - seen.completed;
    (seen, took)
}

#[test]
fn how_a_build_ended_is_true_of_what_it_left_whatever_fails() {
    let mut all = Seen::default();
    for seed in seeds(0..40) {
        eprintln!("seed {seed}");
        let (seen, took) = run(seed, Faults::all());
        eprintln!("  {took:?} ms, {seen:?}");
        all.add(&seen);
    }
    let Seen {
        lost,
        silent,
        busy,
        failed,
        forgotten,
        reset,
        sent_again,
        completed,
        ended_failed,
    } = all;
    for (what, times) in [
        ("lost", lost),
        ("silent", silent),
        ("busy", busy),
        ("failed", failed),
        ("forgotten", forgotten),
        ("reset", reset),
        ("sent again", sent_again),
        ("completed", completed),
        ("ended as failed", ended_failed),
    ] {
        assert!(times > 0, "no run met this: {what}");
    }
}

/// Without a fault every operation completes, and takes as long as its own work: its node's, the
/// upload's, and the wait for a node that has its hands full.
#[test]
fn a_build_in_a_sound_cell_completes_within_its_own_work() {
    for seed in seeds(0..20) {
        let (seen, took) = run(seed, Faults::default());
        assert_eq!(seen.ended_failed, 0, "seed {seed}");
        for ms in took {
            assert!(ms <= 2 * 120_000 + 60_000 + 30_000, "seed {seed}: {ms} ms");
        }
    }
}
