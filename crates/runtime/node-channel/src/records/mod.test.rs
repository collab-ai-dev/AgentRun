use super::RecordVersion;
use super::backing::{Grant, MemoryBackingSpec};
use super::peer::PeerSeed;
use crate::ContractVersion;

#[test]
fn a_record_names_the_channel_version_this_build_writes() {
    let version = RecordVersion::default();
    assert_eq!(ContractVersion::from(version), ContractVersion::REMOTE);
}

#[test]
fn a_memory_specification_reads_with_unknown_fields_and_defaults() {
    let json = serde_json::json!({
        "sandbox": "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6",
        "execution": 2,
        "incarnation": "i-1",
        "manifest": "{}",
        "source": "sha256:00",
        "tenant_id": "t0a1b2c3",
        "grants": [{"blob": "sha256:11", "copy": "0190f1e2d3c47a5b8c6d7e8f90a1b2c3"}],
        "listener_path": "/s/m/l",
        "state_dir": "/s/m",
        "prefetch_pages": 0,
        "fault_deadline_ms": 30000,
        "a_later_field": true,
    });
    let spec: MemoryBackingSpec = serde_json::from_value(json).unwrap();
    assert_eq!(spec.version, RecordVersion::CURRENT);
    assert_eq!(spec.grants.len(), 1);
    assert_eq!(
        spec.grants.first().map(|grant: &Grant| grant.blob.as_str()),
        Some("sha256:11")
    );
    assert!(spec.device.is_none());
}

#[test]
fn a_seed_carries_no_version() {
    let seed = serde_json::json!({"digests": [], "peers": [], "expires_at": 1});
    let decoded: PeerSeed = serde_json::from_value(seed).unwrap();
    assert!(
        serde_json::to_value(&decoded)
            .unwrap()
            .get("version")
            .is_none()
    );
}

#[test]
fn a_disk_read_record_states_its_runs_as_byte_extents_of_the_disk() {
    let record = super::backing::DiskReadRecord {
        version: RecordVersion::default(),
        reads: 3,
        full: false,
        block_bytes: 4096,
        runs: vec![[10, 2], [0, 1]],
    };
    assert_eq!(record.extents(), vec![(40_960, 8192), (0, 4096)]);
    let text = serde_json::to_string(&record).unwrap();
    let back: super::backing::DiskReadRecord = serde_json::from_str(&text).unwrap();
    assert_eq!(back, record);
}
