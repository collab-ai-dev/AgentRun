use agentrun_internal_api::models::{
    ArtifactManifest, ArtifactState, CoordinatorPlan, Disposition, InternalError,
    NodeOperationDisposition, NodeOperationPhase, NodePublicationFailure, NodePublicationPhase,
    NodePublicationStatus, NodePublishStartup, NodeTemplatePublishRequest, ObjectCopyRef,
    OperationKind, OperationStatus, PublishedStartupPlan, RegisteredTemplateRef, RestoreFormat,
    SealedArtifactDescriptor, StartupSnapshotOf, TemplateStart, TemplateTools, ToolsImage,
};

use agentrun_artifact_format::test_support::{self, Overlay};
use agentrun_artifact_format::{Blob, Frozen, RootRole};

use super::*;
use crate::registry::Registry;
use crate::testkit::{Rig, die_at_each_call, lease, node_record, operation};

fn sealed() -> SealedArtifactDescriptor {
    SealedArtifactDescriptor {
        artifact_id: "ck1".to_owned(),
        cpu_template: "intel-v1".to_owned(),
        restore_format: RestoreFormat {
            family: "fc".to_owned(),
            revision: 1,
            virt: None,
            guest_link: None,
        },
        ..SealedArtifactDescriptor::default()
    }
}

/// The version that the node published: a root over one layer.
fn overlay() -> Overlay {
    test_support::overlay("python")
}

/// A frozen manifest as an answer carries it.
fn fields(manifest: &Frozen<Manifest>) -> HashMap<String, Value> {
    serde_json::from_value(test_support::json(manifest)).unwrap()
}

fn published() -> NodeTemplatePublished {
    let images = overlay();
    let blobs = [&images.root, &images.layer];
    let blobs = blobs.into_iter().flat_map(|m| m.document().blobs.iter());
    let copy = |(blob, n): (&Blob, usize)| ObjectCopyRef {
        name: blob.digest.to_string(),
        copy: format!("c{n}"),
        new: Some(n < 2),
    };
    let copies: Vec<ObjectCopyRef> = blobs.zip(0..).map(copy).collect();
    NodeTemplatePublished {
        manifest_digest: images.root.digest().to_string(),
        manifest: fields(&images.root),
        lower_manifests: vec![fields(&images.layer)],
        durable_location: format!("origin://o/objects/{}.c0", copies[0].name),
        copies,
        virtual_size: 1 << 30,
        startup: Some(sealed()),
        ..NodeTemplatePublished::default()
    }
}

fn disposition(d: Disposition, phase: NodeOperationPhase, done: bool) -> NodeOperationDisposition {
    NodeOperationDisposition {
        disposition: d,
        phase,
        template_published: done.then(published),
        ..NodeOperationDisposition::default()
    }
}

fn plan() -> TemplatePublishPlan {
    TemplatePublishPlan {
        request: NodeTemplatePublishRequest {
            sandbox_id: "sbx".to_owned(),
            origin: "o".to_owned(),
            source: RegisteredTemplateRef {
                artifact_id: "tpl-v1".to_owned(),
                ..RegisteredTemplateRef::default()
            },
            startup: Some(NodePublishStartup {
                snapshot_artifact_id: "ck1".to_owned(),
                version_artifact_id: "tpl-v2".to_owned(),
                snapshot_of: StartupSnapshotOf::Version,
                tools: Some(TemplateTools {
                    release: "2026.11".to_owned(),
                    image: ToolsImage::default(),
                    kernels: None,
                }),
                ..NodePublishStartup::default()
            }),
            ..NodeTemplatePublishRequest::default()
        },
        name: "python".to_owned(),
        artifact_id: "tpl-v2".to_owned(),
        startup: Some(PublishedStartupPlan {
            snapshot_artifact_id: "ck1".to_owned(),
            snapshot_of: StartupSnapshotOf::Version,
            vcpus: 2,
            mem_mib: 2048,
            ..PublishedStartupPlan::default()
        }),
        ..TemplatePublishPlan::default()
    }
}

fn publish_op(rig: &Rig) -> InternalOperationView {
    let mut view = operation(OperationKind::TemplatePublish, 5);
    let mut plan = plan();
    plan.request.mutation.operation_id = view.operation_id;
    view.coordinator_plan = Some(CoordinatorPlan {
        source_node: Some(node_record("n1", 1, true).instance),
        template_publish: Some(plan),
        ..CoordinatorPlan::default()
    });
    rig.store.add_operation(view.clone());
    view
}

fn published_status() -> NodePublicationStatus {
    NodePublicationStatus {
        phase: NodePublicationPhase::Published,
        manifest: Some(ArtifactManifest::default()),
        manifest_digest: Some("sha256:00".to_owned()),
        durable_location: Some("origin://o/roots/x".to_owned()),
        copies: Some(Vec::new()),
        object_count: Some(0),
        ..NodePublicationStatus::default()
    }
}

#[test]
fn a_disposition_reads_as_a_publication() {
    assert_eq!(
        judge(&disposition(
            Disposition::Indeterminate,
            NodeOperationPhase::Checkpointing,
            false
        )),
        Publication::Running
    );
    assert!(matches!(
        judge(&disposition(
            Disposition::Applied,
            NodeOperationPhase::Applied,
            true
        )),
        Publication::Applied(_)
    ));
    // An applied publication with no startup checkpoint is the node's fault.
    let mut no_startup = disposition(Disposition::Applied, NodeOperationPhase::Applied, true);
    if let Some(p) = no_startup.template_published.as_mut() {
        p.startup = None;
    }
    assert!(matches!(judge(&no_startup), Publication::Failed(e) if !e.retryable));
    let mut failed = disposition(Disposition::NotApplied, NodeOperationPhase::Failed, false);
    failed.error = Some(InternalError {
        code: InternalErrorCode::CapacityUnavailable,
        retryable: true,
        ..InternalError::default()
    });
    assert!(matches!(
        judge(&failed),
        Publication::Failed(e) if e.retryable && e.code == InternalErrorCode::CapacityUnavailable
    ));
}

#[test]
fn the_registration_binds_the_published_images_and_the_startup_checkpoint() {
    let class = NodeClass {
        restore_format: sealed().restore_format,
        cpu_template: "intel-v1".to_owned(),
    };
    let mut asked = plan();
    asked.grants = vec!["tenant02".to_owned(), "tenant03".to_owned()];
    asked.start = Some(TemplateStart {
        argv: vec!["serve".to_owned()],
        ..TemplateStart::default()
    });
    let r = registration("tenant01", &asked, &published(), class, 77).unwrap();
    assert_eq!(r.artifact_id, "tpl-v2");
    assert_eq!(r.name, "python");
    assert_eq!(r.owner, "tenant01");
    assert_eq!(r.grants.as_ref(), Some(&asked.grants));
    assert_eq!(r.start, asked.start);
    assert_eq!(r.durable_location, published().durable_location);
    // Two documents and two layers, each once and in order.
    assert_eq!(r.copies, published().copies);
    let mut named: Vec<_> = r.copies.iter().map(|copy| copy.name.clone()).collect();
    named.sort();
    assert_eq!((named.len(), &r.object_digests), (4, &named));
    assert_eq!(r.virtual_size, 1 << 30);
    assert_eq!(r.tools_release.as_deref(), Some("2026.11"));
    let startup = r.startup.unwrap();
    assert_eq!(startup.artifact_id, "ck1");
    assert_eq!((startup.vcpus, startup.mem_mib), (2, 2048));
    assert_eq!(startup.class.cpu_template, "intel-v1");
    assert_eq!(startup.producer, TemplateStartupProducer::Start);
    // A checkpoint of the source carries its memory: the version takes no other.
    let mut of_source = plan();
    if let Some(startup) = of_source.startup.as_mut() {
        startup.snapshot_of = StartupSnapshotOf::Source;
    }
    let r = registration(
        "tenant01",
        &of_source,
        &published(),
        NodeClass::default(),
        0,
    )
    .unwrap();
    assert_eq!(r.startup.unwrap().producer, TemplateStartupProducer::Source);
    let mut no_startup = plan();
    no_startup.startup = None;
    assert!(registration("t", &no_startup, &published(), NodeClass::default(), 0).is_none());
}

#[tokio::test]
async fn a_publication_runs_through_seal_publication_and_registration() {
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;

    // No disposition: the node is asked to publish, once.
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert_eq!(rig.nodes.state.lock().publishes.len(), 1);
    assert_eq!(rig.nodes.state.lock().publishes[0].0, "sbx");
    let view = rig.store.operation_view(view.operation_id);
    assert_eq!(view.phase, OperationPhase::Checkpointing);

    // Still running: nothing moves.
    rig.nodes.state.lock().dispositions.insert(
        view.operation_id,
        disposition(
            Disposition::Indeterminate,
            NodeOperationPhase::Checkpointing,
            false,
        ),
    );
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert!(rig.store.state.lock().seals.is_empty());

    // Applied, and its checkpoint published: sealed, readied, registered, completed.
    rig.nodes.state.lock().dispositions.insert(
        view.operation_id,
        disposition(Disposition::Applied, NodeOperationPhase::Applied, true),
    );
    rig.nodes.state.lock().publication = Some(published_status());
    {
        let mut s = rig.store.state.lock();
        s.ready_record.restore_format = Some(sealed().restore_format);
        s.ready_record.cpu_template = Some("intel-v1".to_owned());
    }
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let s = rig.store.state.lock();
    assert_eq!(s.seals[0].0, "ck1");
    assert_eq!(s.readies[0].0, "ck1");
    assert_eq!(s.registrations.len(), 1);
    assert_eq!(s.registrations[0].artifact_id, "tpl-v2");
    assert_eq!(
        s.registrations[0]
            .startup
            .as_ref()
            .unwrap()
            .class
            .cpu_template,
        "intel-v1"
    );
    let ended = &s.operations[&view.operation_id];
    assert_eq!(ended.status, OperationStatus::Completed);
    let made = serde_json::json!({
        "owner": view.tenant_id, "name": "python", "version": 1, "artifact_id": "tpl-v2",
        "startup_artifact_id": "ck1"
    });
    assert_eq!(ended.result.as_ref().unwrap()["template"], made);
    assert_eq!(
        rig.nodes.state.lock().publishes.len(),
        1,
        "the publication is never sent twice"
    );
}

#[tokio::test]
async fn a_pass_resumes_from_its_progress_after_the_worker_died() {
    // Crash point: the checkpoint is sealed and its publication runs when the worker dies.
    // Another worker resumes from the operation's progress: it seals nothing again, reads the
    // node's recorded outcome again and registers the version.
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    rig.nodes.state.lock().dispositions.insert(
        view.operation_id,
        disposition(Disposition::Applied, NodeOperationPhase::Applied, true),
    );
    rig.nodes.state.lock().publication = Some(NodePublicationStatus {
        phase: NodePublicationPhase::Uploading,
        ..NodePublicationStatus::default()
    });
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let view = rig.store.operation_view(view.operation_id);
    assert_eq!(
        view.artifact_progress.as_ref().map(|p| p.state),
        Some(ArtifactProgressState::Publishing)
    );
    rig.nodes.state.lock().publication = Some(published_status());
    {
        let mut s = rig.store.state.lock();
        s.ready_record.restore_format = Some(sealed().restore_format);
        s.ready_record.cpu_template = Some("intel-v1".to_owned());
    }
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let s = rig.store.state.lock();
    assert_eq!(s.seals.len(), 1, "the checkpoint is sealed once");
    assert_eq!(s.registrations.len(), 1);
    let digest = overlay().root.digest().to_string();
    assert_eq!(s.registrations[0].manifest_digest, digest);
    assert_eq!(
        s.operations[&view.operation_id].status,
        OperationStatus::Completed
    );
}

#[tokio::test]
async fn a_node_that_forgot_the_publication_is_asked_again() {
    // Crash point: the node restarted while it published; its disposition is gone.
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let view = rig.store.operation_view(view.operation_id);
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert_eq!(rig.nodes.state.lock().publishes.len(), 2);
}

#[tokio::test]
async fn a_failed_publication_fails_the_operation_with_its_error() {
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    let mut failed = disposition(Disposition::NotApplied, NodeOperationPhase::Failed, false);
    failed.error = Some(InternalError {
        code: InternalErrorCode::UnsupportedCombination,
        message: "the guest did not freeze".to_owned(),
        ..InternalError::default()
    });
    rig.nodes
        .state
        .lock()
        .dispositions
        .insert(view.operation_id, failed);
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let v = rig.store.operation_view(view.operation_id);
    assert_eq!(v.status, OperationStatus::Failed);
    assert_eq!(
        v.error.unwrap().code,
        InternalErrorCode::UnsupportedCombination
    );
    assert!(rig.store.state.lock().registrations.is_empty());
}

/// A node that publishes no template answers so for as long as it is asked: nothing started, and
/// the caller hears it at once. A busy one is asked again.
#[tokio::test]
async fn a_publication_the_node_refuses_for_good_fails_and_a_busy_node_is_asked_again() {
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    rig.nodes.state.lock().publish_refused = Some((InternalErrorCode::CapacityUnavailable, 503));
    assert!(pass(&rig.ctx, &registry, &l, view.clone()).await.is_err());
    let waiting = rig.store.operation_view(view.operation_id);
    assert_ne!(waiting.status, OperationStatus::Failed);

    rig.nodes.state.lock().publish_refused = Some((InternalErrorCode::UnsupportedCombination, 400));
    let ended = pass(&rig.ctx, &registry, &l, waiting).await.unwrap();
    assert_eq!(ended, Outcome::Done);
    let failed = rig.store.operation_view(view.operation_id);
    assert_eq!(failed.status, OperationStatus::Failed);
    let code = failed.error.unwrap().code;
    assert_eq!(code, InternalErrorCode::UnsupportedCombination);
}

/// The images are there, and the checkpoint's upload failed at the node.
#[tokio::test]
async fn a_version_whose_checkpoint_was_not_published_is_not_registered() {
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    let applied = disposition(Disposition::Applied, NodeOperationPhase::Applied, true);
    (rig.nodes.state.lock().dispositions).insert(view.operation_id, applied);
    rig.nodes.state.lock().publication = Some(NodePublicationStatus {
        phase: NodePublicationPhase::Failed,
        failure: Some(NodePublicationFailure {
            reason: "the origin refused the upload".to_owned(),
            ..NodePublicationFailure::default()
        }),
        ..NodePublicationStatus::default()
    });
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let failed = rig.store.operation_view(view.operation_id);
    assert_eq!(failed.status, OperationStatus::Failed);
    let error = failed.error.unwrap();
    assert_eq!(error.code, InternalErrorCode::PublicationFailed);
    assert_eq!(error.message, "the origin refused the upload");
    let store = rig.store.state.lock();
    assert!(store.readies.is_empty() && store.registrations.is_empty());
}

#[tokio::test]
async fn a_checkpoint_that_still_uploads_is_written_once_and_readied_once() {
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    let applied = disposition(Disposition::Applied, NodeOperationPhase::Applied, true);
    (rig.nodes.state.lock().dispositions).insert(view.operation_id, applied);
    rig.nodes.state.lock().publication = Some(NodePublicationStatus {
        phase: NodePublicationPhase::Uploading,
        ..NodePublicationStatus::default()
    });
    let mut writes = Vec::new();
    for _ in 0..3 {
        let view = rig.store.operation_view(view.operation_id);
        pass(&rig.ctx, &registry, &l, view).await.unwrap();
        writes.push(rig.store.state.lock().updates.len());
    }
    // The seal, and that it publishes: the later passes learned nothing.
    assert_eq!(writes, [2, 2, 2]);
    assert!(rig.store.state.lock().readies.is_empty());
    let waits = rig.store.operation_view(view.operation_id);
    let progress = waits.artifact_progress.as_ref().unwrap().state;
    assert_eq!(progress, ArtifactProgressState::Publishing);

    rig.nodes.state.lock().publication = Some(published_status());
    {
        let mut s = rig.store.state.lock();
        s.ready_record.restore_format = Some(sealed().restore_format);
        s.ready_record.cpu_template = Some("intel-v1".to_owned());
    }
    pass(&rig.ctx, &registry, &l, waits).await.unwrap();
    assert_eq!(rig.store.state.lock().readies.len(), 1);
}

#[tokio::test]
async fn a_publication_node_that_left_fails_retryable() {
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, false)]);
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let v = rig.store.operation_view(view.operation_id);
    assert_eq!(v.status, OperationStatus::Failed);
    assert!(v.error.unwrap().retryable);
}

#[tokio::test]
async fn a_seal_the_store_refuses_fails_the_operation_instead_of_readying_forever() {
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    rig.nodes.state.lock().dispositions.insert(
        view.operation_id,
        disposition(Disposition::Applied, NodeOperationPhase::Applied, true),
    );
    rig.nodes.state.lock().publication = Some(published_status());
    // The artifact is still staging: the seal named another operation than the one that
    // staged it.
    {
        let mut s = rig.store.state.lock();
        s.seal_conflict = Some("the seal names another operation than the artifact's".to_owned());
        s.ready_record.state = ArtifactState::Staging;
    }
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let failed = rig.store.operation_view(view.operation_id);
    assert_eq!(failed.status, OperationStatus::Failed);
    assert_eq!(
        failed.error.as_ref().unwrap().code,
        InternalErrorCode::LifecycleConflict
    );
    assert!(
        rig.store.state.lock().readies.is_empty(),
        "nothing readies an unsealed artifact"
    );
    assert!(
        rig.nodes.state.lock().publications.is_empty(),
        "no publication starts for an unsealed artifact"
    );
}

#[tokio::test]
async fn a_seal_whose_answer_was_lost_finds_the_artifact_sealed_and_moves_on() {
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    rig.nodes.state.lock().dispositions.insert(
        view.operation_id,
        disposition(Disposition::Applied, NodeOperationPhase::Applied, true),
    );
    rig.nodes.state.lock().publication = Some(NodePublicationStatus {
        phase: NodePublicationPhase::Uploading,
        ..published_status()
    });
    {
        let mut s = rig.store.state.lock();
        s.seal_conflict = Some("artifact ck1 is sealed, not staging".to_owned());
        s.ready_record.state = ArtifactState::Sealed;
        s.ready_record.operation_id = Some(sealed().operation_id);
    }
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let v = rig.store.operation_view(view.operation_id);
    assert_ne!(v.status, OperationStatus::Failed);
    assert_eq!(v.phase, OperationPhase::Distributing);
    assert_eq!(
        rig.nodes.state.lock().publications.len(),
        1,
        "the checkpoint's publication starts"
    );
}

#[tokio::test]
async fn a_ready_the_store_refuses_for_good_fails_the_publication() {
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    rig.nodes.state.lock().dispositions.insert(
        view.operation_id,
        disposition(Disposition::Applied, NodeOperationPhase::Applied, true),
    );
    rig.nodes.state.lock().publication = Some(published_status());
    rig.store.state.lock().ready_conflict = Some("artifact ck1 is staging, not sealed".to_owned());
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let v = rig.store.operation_view(view.operation_id);
    assert_eq!(v.status, OperationStatus::Failed);
    let progress = v.artifact_progress.unwrap();
    assert_eq!(progress.state, ArtifactProgressState::PublicationFailed);
    assert!(
        progress.error.unwrap().contains("staging, not sealed"),
        "the failure names the store's refusal"
    );
    assert!(rig.store.state.lock().registrations.is_empty());
}

#[tokio::test]
async fn an_artifact_ready_already_is_ready_whatever_its_node_kept_of_it() {
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    rig.nodes.state.lock().dispositions.insert(
        view.operation_id,
        disposition(Disposition::Applied, NodeOperationPhase::Applied, true),
    );
    // The node gave its files up after an earlier pass, so it names no copies now.
    rig.nodes.state.lock().publication = Some(NodePublicationStatus {
        copies: Some(Vec::new()),
        ..published_status()
    });
    {
        let mut s = rig.store.state.lock();
        s.ready_conflict = Some("artifact ck1 is ready with other copies".to_owned());
        s.ready_record.state = ArtifactState::Ready;
        s.ready_record.operation_id = Some(published_status().operation_id);
        s.ready_record.restore_format = Some(sealed().restore_format);
        s.ready_record.cpu_template = Some("intel-v1".to_owned());
    }
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let v = rig.store.operation_view(view.operation_id);
    assert_eq!(v.status, OperationStatus::Completed, "{:?}", v.error);
}

#[tokio::test]
async fn a_copy_a_collection_took_is_published_again() {
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    rig.nodes.state.lock().dispositions.insert(
        view.operation_id,
        disposition(Disposition::Applied, NodeOperationPhase::Applied, true),
    );
    rig.nodes.state.lock().publication = Some(published_status());
    let stale = vec!["sha256:01".to_owned()];
    {
        let mut s = rig.store.state.lock();
        s.ready_stale = vec![stale.clone()];
        s.ready_record.restore_format = Some(sealed().restore_format);
        s.ready_record.cpu_template = Some("intel-v1".to_owned());
    }
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let v = rig.store.operation_view(view.operation_id);
    assert_eq!(v.status, OperationStatus::Running);
    assert_eq!(v.phase, OperationPhase::Distributing);
    {
        let nodes = rig.nodes.state.lock();
        let told: Vec<_> = nodes.publications.iter().map(|p| &p.1.stale).collect();
        assert_eq!(told, vec![&None, &Some(stale)]);
        assert_eq!(nodes.publications[1].1.fence, l.fence());
    }

    // The node stored a new copy of it: the next pass readies the artifact.
    pass(&rig.ctx, &registry, &l, v).await.unwrap();
    let v = rig.store.operation_view(view.operation_id);
    assert_eq!(v.status, OperationStatus::Completed);
    assert_eq!(rig.store.state.lock().readies.len(), 2);
}

/// Runs a publication whose node answers `published`, and whose checkpoint's publication ends at
/// once; answers the operation.
async fn publish(rig: &Rig, published: NodeTemplatePublished) -> InternalOperationView {
    let view = publish_op(rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(rig, &view).await;
    let mut applied = disposition(Disposition::Applied, NodeOperationPhase::Applied, true);
    applied.template_published = Some(published);
    let id = view.operation_id;
    (rig.nodes.state.lock().dispositions).insert(id, applied);
    rig.nodes.state.lock().publication = Some(published_status());
    rig.store.state.lock().ready_record.restore_format = Some(sealed().restore_format);
    rig.store.state.lock().ready_record.cpu_template = Some("intel-v1".to_owned());
    pass(&rig.ctx, &registry, &l, view).await.unwrap();
    rig.store.operation_view(id)
}

/// Each answer breaks one rule. None becomes the newest version of the name.
#[tokio::test]
async fn a_publication_that_is_no_whole_version_is_not_registered() {
    type Break = fn(&mut NodeTemplatePublished);
    let breaks: [(&str, Break); 8] = [
        ("the root lies over no layer", |p| {
            let (disk, _) = test_support::image("disk", RootRole::Disk);
            p.manifest_digest = disk.digest().to_string();
            p.manifest = fields(&disk);
            p.lower_manifests.clear();
        }),
        ("the root's is no manifest", |p| {
            p.manifest.remove("blobs");
        }),
        ("the root's manifest is", |p| {
            p.manifest_digest = overlay().layer.digest().to_string();
        }),
        ("layer 1's is no manifest", |p| {
            p.lower_manifests[0].insert("kind".to_owned(), "disk".into());
        }),
        ("no copy of", |p| drop(p.copies.pop())),
        ("which no manifest names", |p| {
            let mut stray = p.copies[1].clone();
            stray.name = format!("sha256:{:064}", 7);
            p.copies.push(stray);
        }),
        ("is no copy of the root's disk chain document", |p| {
            // A copy of the version, and not the one by which a node finds its root.
            p.durable_location = format!("origin://o/objects/{}.c1", p.copies[1].name);
        }),
        ("is no copy of the root's disk chain document", |p| {
            p.copies[0].copy = "c9".to_owned();
        }),
    ];
    for (why, change) in breaks {
        let rig = Rig::new();
        let mut published = published();
        change(&mut published);
        let ended = publish(&rig, published).await;
        assert_eq!(ended.status, OperationStatus::Failed, "{why}");
        let error = ended.error.unwrap();
        assert_eq!(error.code, InternalErrorCode::PublicationFailed);
        assert!(
            !error.retryable && error.message.contains(why),
            "{why}: {error:?}"
        );
        assert!(rig.store.state.lock().registrations.is_empty(), "{why}");
    }
}

/// The node answers the checkpoint of another build.
#[tokio::test]
async fn a_checkpoint_of_another_name_is_neither_sealed_nor_registered() {
    let rig = Rig::new();
    let mut published = published();
    published.startup.as_mut().unwrap().artifact_id = "ck7".to_owned();
    let ended = publish(&rig, published).await;
    assert_eq!(ended.status, OperationStatus::Failed);
    let message = ended.error.unwrap().message;
    assert!(
        message.contains("ck7") && message.contains("ck1"),
        "{message}"
    );
    let store = rig.store.state.lock();
    assert!(store.seals.is_empty() && store.registrations.is_empty());
}

/// The store answers another version of the name: the operation made none.
#[tokio::test]
async fn a_registration_answered_with_another_version_completes_nothing() {
    let rig = Rig::new();
    rig.store.state.lock().registered_as = Some("tpl-v1".to_owned());
    let ended = publish(&rig, published()).await;
    assert_eq!(ended.status, OperationStatus::Failed);
    assert_eq!(ended.result, None);
    let error = ended.error.unwrap();
    assert_eq!(error.code, InternalErrorCode::LifecycleConflict);
    assert!(error.message.contains("tpl-v1"), "{}", error.message);
}

/// The name is another kind of template's, say. A store that is only busy is asked again.
#[tokio::test]
async fn a_version_the_store_refuses_fails_its_publication_and_a_busy_store_does_not() {
    let rig = Rig::new();
    let view = publish_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    let applied = disposition(Disposition::Applied, NodeOperationPhase::Applied, true);
    (rig.nodes.state.lock().dispositions).insert(view.operation_id, applied);
    rig.nodes.state.lock().publication = Some(published_status());
    {
        let mut s = rig.store.state.lock();
        s.ready_record.restore_format = Some(sealed().restore_format);
        s.ready_record.cpu_template = Some("intel-v1".to_owned());
        s.registration_refused = Some((InternalErrorCode::Internal, 503));
    }
    assert!(pass(&rig.ctx, &registry, &l, view.clone()).await.is_err());
    let waiting = rig.store.operation_view(view.operation_id);
    assert_ne!(waiting.status, OperationStatus::Failed);

    rig.store.state.lock().registration_refused = Some((InternalErrorCode::Forbidden, 403));
    pass(&rig.ctx, &registry, &l, waiting).await.unwrap();
    let failed = rig.store.operation_view(view.operation_id);
    assert_eq!(failed.status, OperationStatus::Failed);
    assert_eq!(failed.result, None);
    assert_eq!(failed.error.unwrap().code, InternalErrorCode::Forbidden);
}

/// A worker may die between any two of its calls: the next one ends the publication as it would
/// have, with one version of the template.
#[tokio::test(start_paused = true)]
async fn a_worker_may_die_at_any_call_of_a_template_s_publication() {
    let publication = || {
        let rig = Rig::live(crate::config::Settings::default());
        let view = publish_op(&rig);
        let made = disposition(Disposition::Applied, NodeOperationPhase::Applied, true);
        {
            let mut nodes = rig.nodes.state.lock();
            nodes.made = Some(made);
            nodes.publication = Some(published_status());
        }
        let mut store = rig.store.state.lock();
        store.registry = vec![node_record("n1", 1, true)];
        store.ready_record.restore_format = Some(sealed().restore_format);
        store.ready_record.cpu_template = Some("intel-v1".to_owned());
        drop(store);
        (rig, view.operation_id)
    };
    let calls = die_at_each_call(publication, |rig, view, after| {
        assert_eq!(view.status, OperationStatus::Completed);
        assert!(after <= 25, "{after} s");
        let template = &view.result.as_ref().unwrap()["template"];
        assert_eq!(template["version"], 1);
        assert_eq!(template["artifact_id"], "tpl-v2");
        let store = rig.store.state.lock();
        let versions = &store.registrations;
        assert!(!versions.is_empty());
        let of = |v: &StoreTemplateRegistration| {
            let mut v = v.clone();
            v.startup.iter_mut().for_each(|s| s.built_at = 0);
            v
        };
        assert!(versions.iter().all(|v| of(v) == of(&versions[0])));
        assert!(store.seals.iter().all(|s| *s == store.seals[0]));
        let nodes = rig.nodes.state.lock();
        assert!(nodes.publishes.iter().all(|p| *p == nodes.publishes[0]));
        assert!(!nodes.readied.is_empty(), "the node waits for a word");
    });
    assert!(calls.await > 12);
}
