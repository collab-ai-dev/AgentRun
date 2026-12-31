#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{GUEST_START, read, write};
use crate::entry::disk_pause::BootRecord;
use crate::error::EngineError;
use crate::testing::FakeNode;

#[test]
fn a_checkpoint_names_what_starts_again_and_never_the_environment() {
    let node = FakeNode::new();
    let id = node.create();
    let mut record = node.engine().get(id).unwrap().entry().record.clone();
    let dir = tempfile::tempdir().unwrap();
    let application = serde_json::from_value(serde_json::json!({
        "command": {"argv": ["server"]},
        "readiness": {"probe": {"kind": "tcp", "port": 80}, "period_ms": 10, "timeout_ms": 100}
    }))
    .unwrap();
    let mut boot = BootRecord {
        environment: Some([("TOKEN".to_owned(), "secret".to_owned())].into()),
        ..BootRecord::default()
    };
    // A guest that was started with nothing leaves no file.
    boot.write(&mut record).unwrap();
    write(dir.path(), &record).unwrap();
    assert_eq!(read(dir.path()).unwrap(), None);

    boot.application = Some(application);
    boot.write(&mut record).unwrap();
    write(dir.path(), &record).unwrap();
    let text = std::fs::read_to_string(dir.path().join(GUEST_START)).unwrap();
    assert!(!text.contains("secret"), "{text}");
    boot.environment = None;
    assert_eq!(read(dir.path()).unwrap(), Some(boot));

    std::fs::write(dir.path().join(GUEST_START), b"{").unwrap();
    let refused = read(dir.path()).unwrap_err();
    assert!(matches!(refused, EngineError::ArtifactUnavailable { .. }));
}
