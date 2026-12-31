#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::time::Duration;

use agentrun_error::BoxError;
use agentrun_identity::TenantId;
use agentrun_internal_api::models as internal;
use agentrun_node::ToolkitImageRef;
use agentrun_node::subsystems::{
    FetchPurpose, PublicationReads, RemoteFile, RemoteStore, RootRead,
};
use sha2::{Digest, Sha256};

use super::{ItemState, WarmUpItem, WarmUpPlace, WarmUpSet, hold_set, hold_set_noting};

/// What the remote process answers of an origin: one that is away may be there later.
fn origin_refuses(reason: impl Into<String>, retryable: bool) -> BoxError {
    BoxError::new(agentrun_node::EngineError::RemoteRefused {
        what: "a fetch".to_owned(),
        reason: reason.into(),
        retryable,
        location: snafu::location!(),
    })
}

/// An origin that serves `bytes` for every object, or refuses every fetch.
struct Origin(Option<Vec<u8>>);

impl RemoteStore for Origin {
    fn fetch(
        &self,
        files: &[RemoteFile],
        into: &Path,
        _deadline_unix_ms: u64,
        _reader: Option<TenantId>,
        _purpose: &FetchPurpose,
    ) -> Result<u64, BoxError> {
        let Some(bytes) = &self.0 else {
            return Err(origin_refuses("no origin", true));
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
        copy: None,
    }
}

/// An origin that names what each fetch asked for, refuses the first `refusals` fetches for a
/// reason that names the count where `varying`, and serves `bytes` after.
struct Flaky {
    bytes: Vec<u8>,
    refusals: u32,
    varying: bool,
    /// Its refusals are for good.
    lost: bool,
    asked: parking_lot::Mutex<Vec<String>>,
}

impl RemoteStore for Flaky {
    fn fetch(
        &self,
        files: &[RemoteFile],
        into: &Path,
        _deadline_unix_ms: u64,
        _reader: Option<TenantId>,
        _purpose: &FetchPurpose,
    ) -> Result<u64, BoxError> {
        let mut asked = self.asked.lock();
        asked.push(files[0].digest.clone());
        let fetch = u32::try_from(asked.len()).unwrap();
        if fetch <= self.refusals {
            let reason = if self.varying {
                format!("the origin is away ({fetch})")
            } else {
                "the origin is away".to_owned()
            };
            return Err(origin_refuses(reason, !self.lost));
        }
        std::fs::write(into.join(&files[0].name), &self.bytes).unwrap();
        Ok(self.bytes.len() as u64)
    }
}

fn noted(origin: &Flaky, set: &WarmUpSet) -> (super::WarmUpReport, Vec<WarmUpItem>) {
    let dir = tempfile::tempdir().unwrap();
    let place = WarmUpPlace {
        remote: origin,
        reads: &NoDocuments,
        toolkits_dir: dir.path(),
        data_dir: dir.path(),
        backends: &BACKENDS,
        origins: &[],
    };
    let mut notes = Vec::new();
    let report = hold_set_noting(
        set,
        &place,
        Duration::from_secs(30),
        Duration::from_millis(1),
        &|| false,
        &mut |item| notes.push(item.clone()),
    );
    (report, notes)
}

#[test]
fn a_pending_item_is_noted_when_its_reason_changes_and_not_at_every_read() {
    let set = WarmUpSet {
        templates: Vec::new(),
        toolkits: vec![image(b"toolkit")],
    };
    // Four reads fail for one reason: one note of it, then one of the hold.
    let origin = Flaky {
        bytes: b"toolkit".to_vec(),
        refusals: 4,
        varying: false,
        lost: false,
        asked: parking_lot::Mutex::new(Vec::new()),
    };
    let (report, notes) = noted(&origin, &set);
    assert!(report.complete);
    assert_eq!(origin.asked.lock().len(), 5);
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert_eq!(notes[0].state, ItemState::Pending);
    assert!(
        notes[0]
            .reason
            .as_deref()
            .unwrap()
            .contains("the origin is away")
    );
    assert_eq!(
        (notes[1].state.clone(), notes[1].reason.clone()),
        (ItemState::Held, None)
    );
    assert_eq!(notes[1].id, set.toolkits[0].digest);

    // A reason that changes is noted each time it does.
    let origin = Flaky {
        bytes: b"toolkit".to_vec(),
        refusals: 3,
        varying: true,
        lost: false,
        asked: parking_lot::Mutex::new(Vec::new()),
    };
    let (report, notes) = noted(&origin, &set);
    assert!(report.complete);
    assert_eq!(notes.len(), 4, "{notes:?}");
    assert!(notes[2].reason.as_deref().unwrap().contains("(3)"));
}

#[test]
fn a_pushed_image_is_fetched_at_the_copy_the_cell_names() {
    let answer: internal::PushedToolkits = serde_json::from_value(serde_json::json!({
        "toolkits": [{
            "digest": image(b"toolkit").digest,
            "size_bytes": 7,
            "copy": "0190d0b1000070008000000000000002",
        }],
    }))
    .unwrap();
    let set = WarmUpSet {
        templates: Vec::new(),
        toolkits: super::toolkits_of(&answer),
    };
    let origin = Flaky {
        bytes: b"toolkit".to_vec(),
        refusals: 0,
        varying: false,
        lost: false,
        asked: parking_lot::Mutex::new(Vec::new()),
    };
    let (report, notes) = noted(&origin, &set);
    assert!(report.complete);
    assert_eq!(notes.len(), 1);
    assert_eq!(
        *origin.asked.lock(),
        vec![format!(
            "objects/{}.0190d0b1000070008000000000000002",
            set.toolkits[0].digest
        )]
    );
}

#[test]
fn a_refusal_is_noted_once() {
    let set = WarmUpSet {
        templates: vec![template(internal::NodeBackend::CloudHv, "origin-1")],
        toolkits: Vec::new(),
    };
    let origin = Flaky {
        bytes: Vec::new(),
        refusals: 0,
        varying: false,
        lost: false,
        asked: parking_lot::Mutex::new(Vec::new()),
    };
    let (report, notes) = noted(&origin, &set);
    assert!(report.complete);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].state, ItemState::Refused);
    assert_eq!(notes[0].kind, "template");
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
fn a_held_template_names_the_files_its_starts_open_and_the_startups_still_to_fill() {
    let mut pushed = template(internal::NodeBackend::Firecracker, "main");
    pushed.tools = Some(internal::ToolsImage {
        digest: "sha256:tools".to_owned(),
        ..Default::default()
    });
    let kernel = |digest: &str| internal::ToolsKernel {
        digest: digest.to_owned(),
        ..Default::default()
    };
    pushed.kernels = Some(vec![kernel("sha256:kernel"), kernel("sha256:pvm")]);
    pushed.startups = vec![internal::RegisteredStartupRef {
        artifact_id: "b1".to_owned(),
        ..Default::default()
    }];
    let (tools, startups) = super::opened_by_starts(&pushed);
    assert_eq!(tools, ["sha256:tools", "sha256:kernel", "sha256:pvm"]);
    assert_eq!(startups, ["b1"]);
    // An item with neither says nothing of them.
    let bare = serde_json::to_value(WarmUpItem::of("template", "a1".to_owned())).unwrap();
    assert_eq!(
        bare,
        serde_json::json!({"kind": "template", "id": "a1", "state": "pending"})
    );
}

#[test]
fn an_image_that_the_origin_lost_is_refused_and_not_asked_for_again() {
    let set = WarmUpSet {
        templates: Vec::new(),
        toolkits: vec![image(b"toolkit")],
    };
    let origin = Flaky {
        bytes: Vec::new(),
        refusals: u32::MAX,
        varying: false,
        lost: true,
        asked: parking_lot::Mutex::new(Vec::new()),
    };
    let (report, notes) = noted(&origin, &set);
    // Nothing is left to wait for.
    assert!(report.complete);
    assert_eq!(report.items[0].state, ItemState::Refused);
    assert_eq!((origin.asked.lock().len(), notes.len()), (1, 1));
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
