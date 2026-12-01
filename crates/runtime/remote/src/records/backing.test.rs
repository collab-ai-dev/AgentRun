use super::{MemoryBackingSpec, Playback, Progress, RootfsBackingOwner};
use crate::testkit::{memory_spec, root_spec, sandbox};

#[test]
fn a_memory_specification_round_trips_with_its_field_names() {
    let dir = tempfile::tempdir().unwrap();
    let spec = memory_spec(dir.path(), 3, "incarnation-1");
    let json = serde_json::to_value(&spec).unwrap();
    for field in [
        "version",
        "sandbox",
        "execution",
        "incarnation",
        "manifest",
        "source",
        "tenant_id",
        "grants",
        "listener_path",
        "state_dir",
        "prefetch_pages",
        "fault_deadline_ms",
        "device",
        "playback",
        "playback_budget_pages",
    ] {
        assert!(json.get(field).is_some(), "{field} is missing from {json}");
    }
    assert!(
        json.get("take_over").is_none(),
        "an absent takeover is not written"
    );
    let back: MemoryBackingSpec = serde_json::from_value(json).unwrap();
    assert_eq!(back, spec);
}

#[test]
fn an_unknown_playback_reads_as_unknown() {
    let playback: Playback = serde_json::from_str("\"a_later_one\"").unwrap();
    assert_eq!(playback, Playback::Unknown);
    let playback: Playback = serde_json::from_str("\"newest_generation\"").unwrap();
    assert_eq!(playback, Playback::NewestGeneration);
}

#[test]
fn a_root_owner_names_its_device() {
    let owner = RootfsBackingOwner {
        version: Default::default(),
        backing: 9,
        pid: 1,
        start_time: 2,
        sandbox: sandbox(),
        execution: 4,
        incarnation: "i".into(),
        ended: false,
        device_id: 12,
        block_device: "/dev/ublkb12".into(),
        base: "/dev/ublkb12".into(),
        lower_bases: Vec::new(),
        lower_devices: Vec::new(),
    };
    let json = serde_json::to_value(&owner).unwrap();
    assert_eq!(json["device_id"], 12);
    assert_eq!(json["block_device"], "/dev/ublkb12");
    let dir = tempfile::tempdir().unwrap();
    let spec = root_spec(dir.path(), 4, "i");
    assert!(spec.owner_path.ends_with("owner.json"));
}

#[test]
fn a_progress_record_is_one_count() {
    let json = serde_json::to_value(Progress {
        version: Default::default(),
        count: 5,
    })
    .unwrap();
    assert_eq!(json["count"], 5);
}
