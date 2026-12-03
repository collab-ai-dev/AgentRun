#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::time::Duration;

use agentrun_error::BoxError;
use agentrun_identity::TenantId;
use agentrun_internal_api::models as internal;
use agentrun_node::ToolkitImageRef;
use agentrun_node::subsystems::{PublicationReads, RemoteFile, RemoteStore, RootRead};
use sha2::{Digest, Sha256};

use super::{ItemState, WarmUpPlace, WarmUpSet, hold_set};

/// An origin that serves `bytes` for every object, or refuses every fetch.
struct Origin(Option<Vec<u8>>);

impl RemoteStore for Origin {
    fn fetch(
        &self,
        files: &[RemoteFile],
        into: &Path,
        _deadline_unix_ms: u64,
        _reader: Option<TenantId>,
    ) -> Result<u64, BoxError> {
        let Some(bytes) = &self.0 else {
            return Err(BoxError::new(crate::error::DaemonError::refused(
                "no origin",
            )));
        };
        std::fs::write(into.join(&files[0].name), bytes).unwrap();
        Ok(bytes.len() as u64)
    }
}

/// A durable location that answers no document.
struct NoDocuments;

impl PublicationReads for NoDocuments {
    fn read_root(&self, _read: RootRead<'_>) -> Result<Vec<u8>, BoxError> {
        Err(BoxError::new(crate::error::DaemonError::refused("no root")))
    }

    fn fetch_document(&self, _key: &str, _deadline_unix_ms: u64) -> Result<Vec<u8>, BoxError> {
        Err(BoxError::new(crate::error::DaemonError::refused(
            "the origin does not answer",
        )))
    }
}

const BACKENDS: [internal::NodeBackend; 1] = [internal::NodeBackend::Firecracker];

fn place<'a>(origin: &'a Origin, dir: &'a Path, origins: &'a [String]) -> WarmUpPlace<'a> {
    WarmUpPlace {
        remote: origin,
        reads: &NoDocuments,
        toolkits_dir: dir,
        data_dir: dir,
        backends: &BACKENDS,
        origins,
    }
}

fn template(backend: internal::NodeBackend, origin: &str) -> internal::RegisteredTemplateRef {
    internal::RegisteredTemplateRef {
        artifact_id: "a0000000000000000000000000000001".to_owned(),
        manifest_digest: format!("sha256:{:x}", Sha256::digest(b"manifest")),
        origin: origin.to_owned(),
        durable_location: Some(format!(
            "origin://{origin}/objects/sha256:{:x}.1",
            Sha256::digest(b"root")
        )),
        backend,
        level: internal::DistributionLevel::Disk,
        ..internal::RegisteredTemplateRef::default()
    }
}

fn image(bytes: &[u8]) -> ToolkitImageRef {
    ToolkitImageRef {
        digest: format!("sha256:{:x}", Sha256::digest(bytes)),
        size_bytes: bytes.len() as u64,
    }
}

#[test]
fn a_set_is_complete_once_every_image_is_held() {
    let dir = tempfile::tempdir().unwrap();
    let set = WarmUpSet {
        templates: Vec::new(),
        toolkits: vec![image(b"toolkit")],
    };
    let origin = Origin(Some(b"toolkit".to_vec()));
    let report = hold_set(
        &set,
        &place(&origin, dir.path(), &[]),
        Duration::from_secs(5),
        &|| false,
    );
    assert!(report.complete);
    assert_eq!(report.items[0].state, ItemState::Held);
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["items"][0]["kind"], "toolkit");
}

#[test]
fn an_unreachable_origin_leaves_the_set_incomplete_at_its_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let set = WarmUpSet {
        templates: Vec::new(),
        toolkits: vec![image(b"toolkit")],
    };
    let origin = Origin(None);
    let report = hold_set(
        &set,
        &place(&origin, dir.path(), &[]),
        Duration::ZERO,
        &|| false,
    );
    assert!(!report.complete);
    assert_eq!(report.items[0].state, ItemState::Pending);
    assert!(report.items[0].reason.is_some());
}

#[test]
fn a_template_of_another_backend_or_origin_is_refused_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let origins = vec!["origin-1".to_owned()];
    let set = WarmUpSet {
        templates: vec![
            template(internal::NodeBackend::CloudHv, "origin-1"),
            template(internal::NodeBackend::Firecracker, "origin-2"),
        ],
        toolkits: Vec::new(),
    };
    let origin = Origin(None);
    let report = hold_set(
        &set,
        &place(&origin, dir.path(), &origins),
        Duration::ZERO,
        &|| false,
    );
    assert!(report.complete);
    assert!(
        report
            .items
            .iter()
            .all(|item| item.kind == "template" && item.state == ItemState::Refused)
    );
    assert!(
        report.items[0]
            .reason
            .as_deref()
            .unwrap()
            .contains("backend")
    );
    assert!(
        report.items[1]
            .reason
            .as_deref()
            .unwrap()
            .contains("origin")
    );
}

#[test]
fn a_template_whose_documents_do_not_answer_stays_pending() {
    let dir = tempfile::tempdir().unwrap();
    let origins = vec!["origin-1".to_owned()];
    let set = WarmUpSet {
        templates: vec![template(internal::NodeBackend::Firecracker, "origin-1")],
        toolkits: Vec::new(),
    };
    let origin = Origin(None);
    let report = hold_set(
        &set,
        &place(&origin, dir.path(), &origins),
        Duration::ZERO,
        &|| false,
    );
    assert!(!report.complete);
    assert_eq!(report.items[0].state, ItemState::Pending);
    assert!(report.items[0].reason.is_some());
}

#[test]
fn a_template_that_names_no_durable_location_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let origins = vec!["origin-1".to_owned()];
    let mut unreadable = template(internal::NodeBackend::Firecracker, "origin-1");
    unreadable.durable_location = None;
    let set = WarmUpSet {
        templates: vec![unreadable],
        toolkits: Vec::new(),
    };
    let origin = Origin(None);
    let report = hold_set(
        &set,
        &place(&origin, dir.path(), &origins),
        Duration::from_secs(5),
        &|| false,
    );
    assert!(report.complete);
    assert_eq!(report.items[0].state, ItemState::Refused);
}

#[test]
fn the_backends_are_the_named_one_or_each_named_binary_under_auto() {
    let mut configuration = agentrun_node_config::NodeConfiguration::default();
    configuration.vmm.backend = Some(agentrun_node_config::Backend::CloudHv);
    assert_eq!(
        super::backends(&configuration),
        [internal::NodeBackend::CloudHv]
    );
    configuration.vmm.backend = Some(agentrun_node_config::Backend::Auto);
    configuration.vmm.firecracker.binary = Some("/usr/bin/firecracker".into());
    assert_eq!(
        super::backends(&configuration),
        [internal::NodeBackend::Firecracker]
    );
}
