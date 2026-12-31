use agentrun_internal_api::models::{
    ArtifactManifest, CoordinatorPlan, Disposition, NodeBootRegistered, NodeOperationDisposition,
    NodeOperationPhase, NodePauseSealed, NodePublicationPhase, NodePublicationStatus, NodeStart,
    NodeTemplatePrepareRequest, OperationKind, OperationStatus, RegisteredTemplateRef,
    ResourceRequest, RestoreFormat, SealedArtifactDescriptor, ToolsImage,
};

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

fn disposition(
    d: Disposition,
    phase: NodeOperationPhase,
    with_seal: bool,
) -> NodeOperationDisposition {
    NodeOperationDisposition {
        disposition: d,
        phase,
        pause_sealed: with_seal.then(|| NodePauseSealed {
            artifact: sealed(),
            ..NodePauseSealed::default()
        }),
        ..NodeOperationDisposition::default()
    }
}

#[test]
fn a_disposition_reads_as_a_build() {
    assert_eq!(
        judge(&disposition(
            Disposition::Indeterminate,
            NodeOperationPhase::Checkpointing,
            false
        )),
        Build::Running
    );
    assert!(matches!(
        judge(&disposition(
            Disposition::Applied,
            NodeOperationPhase::Applied,
            true
        )),
        Build::Sealed(_)
    ));
    assert!(matches!(
        judge(&disposition(
            Disposition::Indeterminate,
            NodeOperationPhase::Sealed,
            true
        )),
        Build::Sealed(_)
    ));
    assert!(matches!(
        judge(&disposition(Disposition::NotApplied, NodeOperationPhase::Prepared, false)),
        Build::Failed(e) if e.retryable
    ));
    assert!(matches!(
        judge(&disposition(
            Disposition::Indeterminate,
            NodeOperationPhase::Failed,
            false
        )),
        Build::Failed(_)
    ));
    assert!(matches!(
        judge(&disposition(Disposition::Applied, NodeOperationPhase::Applied, false)),
        Build::Failed(e) if !e.retryable
    ));
}

fn request() -> NodeTemplatePrepareRequest {
    let mut r = NodeTemplatePrepareRequest {
        artifact_id: "ck1".to_owned(),
        sandbox_id: "build".to_owned(),
        resources: ResourceRequest {
            vcpus: 2,
            mem_mib: 1024,
            disk_mib: 0,
            scratch_mib: None,
        },
        ..NodeTemplatePrepareRequest::default()
    };
    r.workload.start = NodeStart::NodeBootRegistered(NodeBootRegistered {
        registered: RegisteredTemplateRef {
            artifact_id: "tpl-v1".to_owned(),
            ..RegisteredTemplateRef::default()
        },
        ..NodeBootRegistered::default()
    });
    r
}

#[test]
fn the_startup_record_names_the_version_and_the_shape() {
    let class = NodeClass {
        restore_format: sealed().restore_format,
        cpu_template: "intel-v1".to_owned(),
    };
    let record = startup_record("tenant01", &request(), class, 77).unwrap();
    assert_eq!(record.template, "tpl-v1");
    assert_eq!(record.owner, "tenant01");
    assert_eq!(record.startup.vcpus, 2);
    assert_eq!(record.startup.built_at, 77);
    assert_eq!(record.startup.tools_drive_digest, None);
    let mut pinned = request();
    if let NodeStart::NodeBootRegistered(boot) = &mut pinned.workload.start {
        boot.registered.tools = Some(ToolsImage {
            digest: "sha256:a1".to_owned(),
            ..ToolsImage::default()
        });
    }
    let record = startup_record("tenant01", &pinned, NodeClass::default(), 77).unwrap();
    assert_eq!(
        record.startup.tools_drive_digest.as_deref(),
        Some("sha256:a1")
    );
    let mut configured = request();
    configured.workload.start = NodeStart::default();
    assert!(startup_record("t", &configured, NodeClass::default(), 0).is_none());
}

fn prepare_op(rig: &Rig) -> InternalOperationView {
    let mut view = operation(OperationKind::TemplatePrepare, 5);
    let mut request = request();
    request.mutation.operation_id = view.operation_id;
    view.coordinator_plan = Some(CoordinatorPlan {
        target_node: Some(node_record("n1", 1, true).instance),
        template_prepare_request: Some(request),
        ..CoordinatorPlan::default()
    });
    rig.store.add_operation(view.clone());
    view
}

#[tokio::test]
async fn a_build_runs_through_seal_publication_and_record() {
    let rig = Rig::new();
    let view = prepare_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;

    // No disposition: the node is asked to build, once.
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    assert_eq!(rig.nodes.state.lock().prepares.len(), 1);
    let view = rig.store.operation_view(view.operation_id);
    assert_eq!(view.phase, OperationPhase::Checkpointing);

    // Sealed and published: sealed, readied, recorded, completed.
    rig.nodes.state.lock().dispositions.insert(
        view.operation_id,
        disposition(Disposition::Applied, NodeOperationPhase::Applied, true),
    );
    rig.nodes.state.lock().publication = Some(NodePublicationStatus {
        phase: NodePublicationPhase::Published,
        manifest: Some(ArtifactManifest::default()),
        manifest_digest: Some("sha256:00".to_owned()),
        durable_location: Some("origin://o/roots/x".to_owned()),
        copies: Some(Vec::new()),
        object_count: Some(0),
        ..NodePublicationStatus::default()
    });
    {
        let mut s = rig.store.state.lock();
        s.ready_record.restore_format = Some(sealed().restore_format);
        s.ready_record.cpu_template = Some("intel-v1".to_owned());
    }
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let s = rig.store.state.lock();
    assert_eq!(s.seals[0].0, "ck1");
    assert_eq!(s.readies[0].0, "ck1");
    assert_eq!(s.startups[0].template, "tpl-v1");
    assert_eq!(s.startups[0].startup.class.cpu_template, "intel-v1");
    let ended = &s.operations[&view.operation_id];
    assert_eq!(ended.status, OperationStatus::Completed);
    let made = serde_json::json!({
        "owner": view.tenant_id, "name": "python", "version": 4, "artifact_id": "tpl-v1",
        "startup_artifact_id": "ck1"
    });
    assert_eq!(ended.result.as_ref().unwrap()["template"], made);
    assert_eq!(
        rig.nodes.state.lock().prepares.len(),
        1,
        "the build is never sent twice"
    );
    assert_eq!(rig.nodes.state.lock().publications[0].1.fence, l.fence());
    assert_eq!(rig.nodes.state.lock().readied, ["ck1"]);
}

/// The version was deleted while its checkpoint was built.
#[tokio::test]
async fn a_checkpoint_the_version_does_not_take_ends_the_build_and_a_busy_store_does_not() {
    let rig = Rig::new();
    let view = prepare_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    rig.nodes.state.lock().dispositions.insert(
        view.operation_id,
        disposition(Disposition::Applied, NodeOperationPhase::Applied, true),
    );
    rig.nodes.state.lock().publication = Some(NodePublicationStatus {
        phase: NodePublicationPhase::Published,
        manifest: Some(ArtifactManifest::default()),
        manifest_digest: Some("sha256:00".to_owned()),
        durable_location: Some("origin://o/roots/x".to_owned()),
        copies: Some(Vec::new()),
        object_count: Some(0),
        ..NodePublicationStatus::default()
    });
    {
        let mut s = rig.store.state.lock();
        s.ready_record.restore_format = Some(sealed().restore_format);
        s.ready_record.cpu_template = Some("intel-v1".to_owned());
        s.startup_refused = Some((InternalErrorCode::Internal, 503));
    }
    assert!(pass(&rig.ctx, &registry, &l, view.clone()).await.is_err());
    let waiting = rig.store.operation_view(view.operation_id);
    assert_ne!(waiting.status, OperationStatus::Failed);

    rig.store.state.lock().startup_refused = Some((InternalErrorCode::NotFound, 404));
    pass(&rig.ctx, &registry, &l, waiting).await.unwrap();
    let failed = rig.store.operation_view(view.operation_id);
    assert_eq!(failed.status, OperationStatus::Failed);
    assert_eq!(failed.error.unwrap().code, InternalErrorCode::NotFound);
}

#[tokio::test]
async fn a_build_that_failed_at_its_node_ends_with_the_node_s_error() {
    let rig = Rig::new();
    let view = prepare_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    let mut failed = disposition(Disposition::NotApplied, NodeOperationPhase::Failed, false);
    let code = InternalErrorCode::SnapshotNotReady;
    failed.error = Some(internal_error(
        code,
        "the start command exited with 1",
        false,
    ));
    let of_node = failed.error.clone();
    (rig.nodes.state.lock().dispositions).insert(view.operation_id, failed);
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let ended = rig.store.operation_view(view.operation_id);
    assert_eq!(ended.status, OperationStatus::Failed);
    assert_eq!(ended.error, of_node);
    let store = rig.store.state.lock();
    assert!(store.seals.is_empty() && store.readies.is_empty() && store.startups.is_empty());
    assert!(rig.nodes.state.lock().publications.is_empty());
}

#[tokio::test]
async fn a_failed_publication_fails_the_build() {
    let rig = Rig::new();
    let view = prepare_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    rig.nodes.state.lock().dispositions.insert(
        view.operation_id,
        disposition(Disposition::Applied, NodeOperationPhase::Applied, true),
    );
    rig.nodes.state.lock().publication = Some(NodePublicationStatus {
        phase: NodePublicationPhase::Failed,
        ..NodePublicationStatus::default()
    });
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let v = rig.store.operation_view(view.operation_id);
    assert_eq!(v.status, OperationStatus::Failed);
    assert_eq!(v.error.unwrap().code, InternalErrorCode::PublicationFailed);
}

#[tokio::test]
async fn a_build_node_that_left_fails_retryable() {
    let rig = Rig::new();
    let view = prepare_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, false)]);
    let l = lease(&rig, &view).await;
    pass(&rig.ctx, &registry, &l, view.clone()).await.unwrap();
    let v = rig.store.operation_view(view.operation_id);
    assert_eq!(v.status, OperationStatus::Failed);
    assert!(v.error.unwrap().retryable);
}

/// A node that started again under another CPU template since it was chosen builds nothing for the
/// class asked: the operation says so at once. A busy one is asked again.
#[tokio::test]
async fn a_build_the_node_refuses_for_good_fails_and_a_busy_node_is_asked_again() {
    let rig = Rig::new();
    let view = prepare_op(&rig);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let l = lease(&rig, &view).await;
    rig.nodes.state.lock().prepare_refused = Some((InternalErrorCode::CapacityUnavailable, 503));
    assert!(pass(&rig.ctx, &registry, &l, view.clone()).await.is_err());
    let waiting = rig.store.operation_view(view.operation_id);
    assert_ne!(waiting.status, OperationStatus::Failed);

    rig.nodes.state.lock().prepare_refused = Some((InternalErrorCode::UnsupportedCombination, 409));
    pass(&rig.ctx, &registry, &l, waiting).await.unwrap();
    let failed = rig.store.operation_view(view.operation_id);
    assert_eq!(failed.status, OperationStatus::Failed);
    assert_eq!(
        failed.error.unwrap().code,
        InternalErrorCode::UnsupportedCombination
    );
}

/// A worker may die between any two of its calls: the next one ends the build as it would have,
/// with one checkpoint under the version.
#[tokio::test(start_paused = true)]
async fn a_worker_may_die_at_any_call_of_a_startup_build() {
    let build = || {
        let rig = Rig::live(crate::config::Settings::default());
        let view = prepare_op(&rig);
        rig.store.state.lock().registry = vec![node_record("n1", 1, true)];
        let made = disposition(Disposition::Applied, NodeOperationPhase::Applied, true);
        {
            let mut nodes = rig.nodes.state.lock();
            nodes.made = Some(made);
            nodes.publication = Some(NodePublicationStatus {
                phase: NodePublicationPhase::Published,
                manifest: Some(ArtifactManifest::default()),
                manifest_digest: Some("sha256:00".to_owned()),
                durable_location: Some("origin://o/roots/x".to_owned()),
                copies: Some(Vec::new()),
                object_count: Some(0),
                ..NodePublicationStatus::default()
            });
        }
        let mut store = rig.store.state.lock();
        store.ready_record.restore_format = Some(sealed().restore_format);
        store.ready_record.cpu_template = Some("intel-v1".to_owned());
        drop(store);
        (rig, view.operation_id)
    };
    let calls = die_at_each_call(build, |rig, view, after| {
        assert_eq!(view.status, OperationStatus::Completed);
        assert!(after <= 25, "{after} s");
        let store = rig.store.state.lock();
        assert!(!store.startups.is_empty());
        let of = |s: &StoreTemplateStartupRecord| StoreTemplateStartupRecord {
            startup: TemplateStartup {
                built_at: 0,
                ..s.startup.clone()
            },
            ..s.clone()
        };
        let first = of(&store.startups[0]);
        assert!(store.startups.iter().all(|s| of(s) == first));
        assert!(store.seals.iter().all(|s| *s == store.seals[0]));
        let nodes = rig.nodes.state.lock();
        assert!(nodes.prepares.iter().all(|p| *p == nodes.prepares[0]));
        assert!(!nodes.readied.is_empty(), "the node waits for a word");
    });
    assert!(calls.await > 12);
}
