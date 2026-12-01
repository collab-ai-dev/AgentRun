use agentrun_identity::{BackendKind, SandboxId};

use super::*;
use crate::owner::OwnerKey;
use crate::test_support::networked_spec;

const DIR: &str = "/srv/vms/fc-00000000000000aa-1";

fn manifest() -> OwnerManifest {
    let sandbox = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap();
    let claim = OwnerClaim::sign(
        &OwnerKey::from_bytes([3; 32]),
        sandbox,
        Some(sandbox.tenant()),
        4,
        [1; 32],
    );
    OwnerManifest {
        version: 9,
        backend_id: BackendId::new(BackendKind::Firecracker, 0xaa, 1).unwrap(),
        pid: 4242,
        process_start_ticks: 123_456,
        owner_lease: claim,
        template: "t0a1b2c3/python:3".into(),
        network_adapter_profile_version: 1,
        io_engine: Some(IoEngine::Async),
        track_dirty_pages: Some(true),
        written_pages: Some(WrittenPages::Pagemap),
        spec: VmDescription::new(networked_spec(DIR).unwrap()).unwrap(),
        netns_path: HostPath::new("/run/netns/ariso-abc").unwrap(),
        tap_queue_fds: vec![3],
        memory: MemoryState::BOOTED,
        attached_fs: Vec::new(),
    }
}

#[test]
fn a_manifest_round_trips_with_its_claim_and_spec() {
    let manifest = manifest();
    let bytes = manifest.encode().unwrap();
    let back = OwnerManifest::decode(&bytes).unwrap();
    assert_eq!(back, manifest);
    back.owner_lease
        .verify(&OwnerKey::from_bytes([3; 32]))
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["backend_id"], "fc-00000000000000aa-1");
    assert_eq!(value["memory"], serde_json::json!({"kind": "booted"}));
    assert!(value.get("attached_fs").is_none());
}

#[test]
fn an_unknown_field_or_a_bad_spec_is_refused() {
    let mut value = serde_json::to_value(manifest()).unwrap();
    value["extra"] = serde_json::json!(0);
    assert!(OwnerManifest::decode(value.to_string().as_bytes()).is_err());
    let mut value = serde_json::to_value(manifest()).unwrap();
    value["spec"]["size"]["vcpus"] = serde_json::json!(3);
    assert!(OwnerManifest::decode(value.to_string().as_bytes()).is_err());
    let mut value = serde_json::to_value(manifest()).unwrap();
    value["memory"] = serde_json::json!({"kind": "paged", "base": "/x"});
    assert!(OwnerManifest::decode(value.to_string().as_bytes()).is_err());
}

#[test]
fn the_fields_that_depend_on_one_another_are_checked() {
    let mut bad = manifest();
    bad.pid = 0;
    assert!(bad.encode().is_err());
    let mut bad = manifest();
    bad.tap_queue_fds = vec![3, 4];
    assert!(bad.check().is_err());
    let mut bad = manifest();
    bad.tap_queue_fds = vec![-1];
    assert!(bad.check().is_err());
    let mut bad = manifest();
    bad.network_adapter_profile_version = 0;
    assert!(bad.check().is_err());
    let mut ok = manifest();
    ok.memory = MemoryState::Layered {
        base: HostPath::new("/srv/mem.base").unwrap(),
        top: None,
        devices: vec![HostPath::new("/dev/ublkb3").unwrap()],
    };
    let back = OwnerManifest::decode(&ok.encode().unwrap()).unwrap();
    assert_eq!(back.memory, ok.memory);
}
