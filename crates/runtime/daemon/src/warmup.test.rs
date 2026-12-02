#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::time::Duration;

use agentrun_error::BoxError;
use agentrun_identity::TenantId;
use agentrun_node::ToolkitImageRef;
use agentrun_node::subsystems::{RemoteFile, RemoteStore};
use sha2::{Digest, Sha256};

use super::{ItemState, WarmUpSet, hold_set};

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
    let report = hold_set(
        &set,
        &Origin(Some(b"toolkit".to_vec())),
        dir.path(),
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
    let report = hold_set(&set, &Origin(None), dir.path(), Duration::ZERO, &|| false);
    assert!(!report.complete);
    assert_eq!(report.items[0].state, ItemState::Pending);
    assert!(report.items[0].reason.is_some());
}
