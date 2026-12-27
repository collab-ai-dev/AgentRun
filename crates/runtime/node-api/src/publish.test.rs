#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agentrun_error::BoxError;
use agentrun_identity::Uuid;
use agentrun_internal_api::models as internal;
use agentrun_node::{LayerPlan, LayerReport, PublishTools};

use super::Publications;
use crate::error::NodeApiError;

#[derive(Debug)]
struct NoTools;

impl PublishTools for NoTools {
    fn encode_layer(
        &self,
        _: &LayerPlan,
        _: &Path,
        _: &Path,
        _: std::time::Instant,
    ) -> Result<LayerReport, BoxError> {
        unreachable!("no publication runs")
    }

    fn build_disk(&self, _: &Path, _: &Path, _: u64, _: &[u8; 16], _: i64) -> Result<(), BoxError> {
        unreachable!("no publication runs")
    }

    fn store(&self, _: &str, _: &Path, _: u64, _: &str, _: Duration) -> Result<(), BoxError> {
        unreachable!("no publication runs")
    }
}

#[test]
fn a_publication_is_answered_from_memory_while_it_runs_and_once_it_ended() {
    let publications = Publications::new(Arc::new(NoTools));
    let operation = Uuid::now_v7();
    assert!(publications.disposition(operation).is_none());
    assert!(publications.admit(operation).unwrap());
    assert!(
        !publications.admit(operation).unwrap(),
        "one publication an operation"
    );
    let running = publications.disposition(operation).unwrap();
    assert_eq!(running.disposition, internal::Disposition::Indeterminate);
    assert_eq!(running.phase, internal::NodeOperationPhase::Checkpointing);
    let published = internal::NodeTemplatePublished {
        manifest_digest: "sha256:aa".to_owned(),
        ..internal::NodeTemplatePublished::default()
    };
    publications.end(operation, Ok(published.clone()));
    let applied = publications.disposition(operation).unwrap();
    assert_eq!(applied.disposition, internal::Disposition::Applied);
    assert_eq!(applied.phase, internal::NodeOperationPhase::Applied);
    assert_eq!(applied.template_published, Some(published));
}

#[test]
fn a_failed_publication_answers_its_error() {
    let publications = Publications::new(Arc::new(NoTools));
    let operation = Uuid::now_v7();
    publications.admit(operation).unwrap();
    publications.end(operation, Err(NodeApiError::unsupported("a frozen cut")));
    let failed = publications.disposition(operation).unwrap();
    assert_eq!(failed.phase, internal::NodeOperationPhase::Failed);
    assert_eq!(failed.disposition, internal::Disposition::NotApplied);
    assert!(failed.error.is_some());
    assert!(failed.template_published.is_none());
}

#[test]
fn two_publications_run_at_once_and_a_third_is_refused_retryable() {
    let publications = Publications::new(Arc::new(NoTools));
    let first = Uuid::now_v7();
    publications.admit(first).unwrap();
    publications.admit(Uuid::now_v7()).unwrap();
    let error = publications.admit(Uuid::now_v7()).unwrap_err();
    assert!(error.to_string().contains("ask again"), "{error}");
    // One that ended gives its place back.
    publications.end(first, Ok(internal::NodeTemplatePublished::default()));
    assert!(publications.admit(Uuid::now_v7()).unwrap());
}

#[test]
fn the_startup_descriptor_names_the_publication_s_operation_not_the_capture_s() {
    let publication = agentrun_node::Mutation {
        operation_id: agentrun_identity::OperationId::from_uuid(Uuid::now_v7()),
        digest: agentrun_identity::SemanticDigest::of_bytes(b"publish"),
        run: None,
    };
    let captured = internal::SealedArtifactDescriptor {
        artifact_id: "art1-t1-ck".to_owned(),
        operation_id: Uuid::now_v7(),
        ..internal::SealedArtifactDescriptor::default()
    };
    let sealed = super::staged_under(captured.clone(), &publication);
    assert_eq!(sealed.operation_id, publication.operation_id.uuid());
    assert_eq!(sealed.artifact_id, captured.artifact_id);
}

/// A version's start whose application may take `timeout_secs` to be ready.
fn start(timeout_secs: u32) -> internal::TemplateStart {
    serde_json::from_value(serde_json::json!({
        "argv": ["/srv/app"],
        "env": {},
        "readiness": {"probe": {"kind": "tcp", "port": 8080}, "period_ms": 1_000,
            "timeout_secs": timeout_secs},
    }))
    .unwrap()
}

#[test]
fn the_build_of_a_version_starts_its_application_as_a_build() {
    let options = super::build_options(Some(&start(30))).unwrap();
    let carried = options.start.unwrap();
    assert_eq!(carried["argv"], serde_json::json!(["/srv/app"]));
    assert_eq!(carried["readiness"]["timeout_secs"], 30);
    assert_eq!(options.role, Some(agentrun_node_store::SandboxRole::Build));
    assert!(super::build_options(None).unwrap().start.is_none());
}

/// The source ran under the sentry with a hook; the version made of it asks for neither.
#[test]
fn a_version_s_vm_is_shaped_by_its_own_start_and_not_by_its_source_s() {
    let mut source: internal::RegisteredTemplateRef = serde_json::from_value(serde_json::json!({
        "artifact_id": format!("art1-t0a1b2c3-{}", "0123456789abcdef".repeat(2)),
        "manifest_digest": format!("sha256:{}", "ab".repeat(32)),
        "origin": "o1",
        "backend": "firecracker",
        "startups": [],
        "level": "head",
        "flat_disk": false,
        "flat_memory": false,
        "start_vm": {"sentry": {}, "before_checkpoint": true, "after_restore": false},
    }))
    .unwrap();
    let mut own = start(30);
    own.dev_shm_mib = Some(200);
    let mut startup = internal::NodePublishStartup::new(
        "art1-snapshot".to_owned(),
        "art1-version".to_owned(),
        internal::StartupSnapshotOf::Version,
    );
    startup.start = Some(own);
    super::own_parts(&mut source, &startup);
    let vm = source.start_vm.as_ref().unwrap();
    assert!(vm.sentry.is_none() && !vm.before_checkpoint);
    assert_eq!(vm.dev_shm_mib, Some(200));
    startup.start = None;
    super::own_parts(&mut source, &startup);
    assert!(source.start_vm.is_none());
}

#[test]
fn a_build_has_the_time_its_application_declares_and_no_more_than_its_publication() {
    let hour = Duration::from_secs(3_600);
    let boot = super::BUILD_BUDGET;
    assert_eq!(super::build_budget(None, hour), boot);
    assert_eq!(
        super::build_budget(Some(&start(1_800)), hour),
        boot + Duration::from_secs(1_800)
    );
    assert_eq!(
        super::build_budget(Some(&start(1_800)), Duration::from_secs(90)),
        Duration::from_secs(90)
    );
}
