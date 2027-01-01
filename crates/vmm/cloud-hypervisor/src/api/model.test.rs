use std::path::Path;

use serde_json::json;

use super::*;

#[test]
fn bodies_name_only_what_the_node_sets() {
    assert_eq!(
        serde_json::to_value(LocalCowUpdate::seal("d1")).unwrap(),
        json!({"id": "d1", "seal": true})
    );
    assert_eq!(
        serde_json::to_value(LocalCowUpdate::switch("d1", "/c/drive-1.1.cow")).unwrap(),
        json!({"id": "d1", "switch": true, "path": "/c/drive-1.1.cow"})
    );
    assert_eq!(
        serde_json::to_value(MemoryRoundBody {
            verb: RoundVerb::GiveBack,
            memory_zero_base: false
        })
        .unwrap(),
        json!({"verb": "give_back"})
    );
    assert_eq!(
        serde_json::to_value(WrittenPagesBody {
            source: WrittenPagesSource::DirtyLog
        })
        .unwrap(),
        json!({"source": "dirty_log"})
    );
    assert_eq!(
        serde_json::to_value(MemoryReadAdviceBody {
            advice: ReadAdvice::Random
        })
        .unwrap(),
        json!({"advice": "random"})
    );
    assert_eq!(
        serde_json::to_value(RateLimitBody {
            id: "net0".into(),
            rate_limiter_config: RateLimiterConfig::default()
        })
        .unwrap(),
        json!({"id": "net0", "rate_limiter_config": {}})
    );
    assert_eq!(
        serde_json::to_value(ResizeBody::default()).unwrap(),
        json!({})
    );
    // A whole capture names its destination alone; a layer its offset; a new image over a zero
    // baseline asks for its zero pages to stay holes.
    let snapshot = |offset: Option<u64>, zero_base: bool, skip_zero: bool| {
        serde_json::to_value(SnapshotBody {
            destination_url: "file:///s".into(),
            memory_layer_offset: offset,
            memory_zero_base: zero_base,
            memory_skip_zero: skip_zero,
        })
        .unwrap()
    };
    assert_eq!(
        snapshot(None, false, false),
        json!({"destination_url": "file:///s"})
    );
    assert_eq!(
        snapshot(Some(4096), false, false),
        json!({"destination_url": "file:///s", "memory_layer_offset": 4096})
    );
    assert_eq!(
        snapshot(Some(0), true, true),
        json!({
            "destination_url": "file:///s",
            "memory_layer_offset": 0,
            "memory_zero_base": true,
            "memory_skip_zero": true,
        })
    );
}

#[test]
fn threads_ahead_are_the_threads_every_guest_has() {
    let threads = ThreadsAhead::every_guest(true, true);
    assert_eq!(threads.total(), 8);
    assert_eq!(
        serde_json::to_value(threads).unwrap(),
        json!({"vcpus": 1, "block": 2, "net": 1, "net_ctl": 1, "vsock": 1, "rng": 1, "balloon": 1})
    );
    assert_eq!(ThreadsAhead::every_guest(false, false).total(), 6);
}

#[test]
fn vm_info_is_read_leniently() {
    let info: VmInfo = serde_json::from_value(json!({
        "state": "Running",
        "memory_actual_size": 3221225472u64,
        "config": {"memory": {"hotplugged_size": 1073741824u64}, "fs": [{"id": "fs-work"}]},
        "device_tree": {"_disk0": {}},
        "unknown": 1
    }))
    .unwrap();
    assert_eq!(info.state, VmState::Running);
    assert_eq!(info.requested_plugged(), Some(1 << 30));
    assert!(info.has_device("fs-work"));
    assert!(info.has_device("_disk0"));
    assert!(!info.has_device("fs-data"));
    let bare: VmInfo = serde_json::from_value(json!({"state": "Paused"})).unwrap();
    assert_eq!(bare.memory_actual_size, None);
    assert!(serde_json::from_value::<VmInfo>(json!({"state": "Sleeping"})).is_err());
}

#[test]
fn a_cpu_profile_is_sent_as_the_vmm_names_a_profile_file() {
    let cpus = |profile: Option<PathBuf>| {
        serde_json::to_value(CpusConfig {
            boot_vcpus: 1,
            max_vcpus: 1,
            kvm_hyperv: false,
            max_phys_bits: None,
            profile,
            core_scheduling: CoreScheduling::Off,
            cpuid_overrides: Vec::new(),
        })
        .unwrap()
    };
    assert_eq!(
        cpus(Some("/p/x.json".into()))["profile"],
        json!({"File": "/p/x.json"})
    );
    assert!(cpus(None).get("profile").is_none());
}

#[test]
fn a_cpuid_override_is_sent_as_the_vmm_reads_one() {
    // The VMM's own configuration drops a field it does not know, so its source is the measure.
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../upstream/cloud-hypervisor/vmm/src/vm_config.rs");
    let source = std::fs::read_to_string(source).unwrap();
    let cpus = serde_json::to_value(CpusConfig {
        boot_vcpus: 4,
        max_vcpus: 4,
        kvm_hyperv: false,
        max_phys_bits: None,
        profile: None,
        core_scheduling: CoreScheduling::Off,
        cpuid_overrides: vec![CpuidOverride::NO_PERFORMANCE_COUNTERS],
    })
    .unwrap();
    let name = "x-cpuid-overrides";
    assert!(source.contains(&format!("rename = \"{name}\"")));
    assert_eq!(
        cpus[name],
        json!([{"leaf": "0xa", "subleaf": "0x0", "eax": "0x0", "ebx": "0x0", "ecx": "0x0", "edx": "0x0"}])
    );
}
