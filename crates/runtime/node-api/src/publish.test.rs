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
    fn encode_layer(&self, _: &LayerPlan, _: &Path, _: &Path) -> Result<LayerReport, BoxError> {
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
