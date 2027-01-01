use agentrun_vmm_ir::test_support::{linux_spec, macos_spec};
use agentrun_vmm_ir::{DiskAtime, KvmAbiClass, RestoreFormatKey, VmDescription};

use super::*;

fn manifest() -> SandboxManifest {
    let spec = VmDescription::new(linux_spec("/c").unwrap()).unwrap();
    SandboxManifest {
        schema_version: SCHEMA_VERSION,
        backend: BACKEND.to_string(),
        cloud_hypervisor_major: 55,
        cloud_hypervisor_build: "55.0.0".to_string(),
        format_key: RestoreFormatKey::cloud_hypervisor(
            KvmAbiClass::Linux {
                major: 6,
                minor: 8,
                pvm: false,
            },
            55,
        )
        .unwrap(),
        template: "t/base:1".to_string(),
        agent_version: "1.7".to_string(),
        snapshot_dir: "cp".to_string(),
        shape: CompatibilityShape::of(&spec),
        rootfs_backing: RootfsBacking::Block {
            path: "cp.d0.cow".to_string(),
            size_bytes: 1 << 30,
            node_local: None,
        },
        writable_disks: Vec::new(),
        scratch: Vec::new(),
        rounds: 0,
        memory_form: MemoryFormText::Image,
        node_local: None,
        remote_base: false,
        network_adapter_profile_version: 1,
        spec,
    }
}

#[test]
fn a_manifest_round_trips_and_refuses_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let written = manifest();
    written.write(dir.path()).unwrap();
    assert_eq!(SandboxManifest::read(dir.path()).unwrap(), Some(written));
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join(SANDBOX_MANIFEST_FILE)).unwrap())
            .unwrap();
    value["surprise"] = serde_json::json!(1);
    std::fs::write(dir.path().join(SANDBOX_MANIFEST_FILE), value.to_string()).unwrap();
    assert!(SandboxManifest::read(dir.path()).is_err());
    assert_eq!(
        SandboxManifest::read(&dir.path().join("none")).unwrap(),
        None
    );
}

#[test]
fn a_manifest_whose_shape_is_not_its_vms_is_refused() {
    let mut bad = manifest();
    bad.shape.disk_atime = DiskAtime::Relatime;
    assert!(bad.check().is_err());
    let mut other = manifest();
    other.backend = "firecracker".into();
    assert!(other.check().is_err());
    let mut schema = manifest();
    schema.schema_version = 11;
    assert!(schema.check().is_err());
}

#[test]
fn the_first_difference_is_named() {
    let ours = manifest().shape;
    let mut theirs = ours.clone();
    assert_eq!(ours.first_difference(&theirs), None);
    theirs.metadata_service = !theirs.metadata_service;
    theirs.disk_atime = DiskAtime::Relatime;
    assert_eq!(ours.first_difference(&theirs), Some("metadata_service"));
    assert_eq!(ours.rootfs.kind, RootKind::LocalChain);
    assert_eq!(ours.tools.agent_wire, "1.7");
    assert_eq!(
        MemoryForm::from(MemoryFormText::Layered),
        MemoryForm::Layered
    );
}

#[test]
fn a_desktop_s_devices_are_part_of_its_shape() {
    let linux = manifest().shape;
    let text = serde_json::to_value(&linux).unwrap();
    assert!(text.get("desktop").is_none(), "{text}");
    let spec = VmDescription::new(macos_spec("/c").unwrap()).unwrap();
    let ours = CompatibilityShape::of(&spec);
    let inputs = vec![InputKind::Tablet, InputKind::Mouse];
    assert_eq!(ours.desktop, Some(DesktopShape { inputs }));
    // A guest that lost a device goes on and does not say so: the restore is refused by name.
    let one = DesktopShape {
        inputs: vec![InputKind::Tablet],
    };
    for changed in [Some(one), None] {
        let theirs = CompatibilityShape {
            desktop: changed,
            ..ours.clone()
        };
        assert_eq!(ours.first_difference(&theirs), Some("desktop"));
    }
}

/// A VMM state whose memory manager saved `ranges`, as upstream writes `state.json`.
fn state(ranges: &[(u64, u64)]) -> Vec<u8> {
    let data: Vec<serde_json::Value> = ranges
        .iter()
        .map(|(gpa, length)| serde_json::json!({"gpa": gpa, "length": length}))
        .collect();
    let manager = serde_json::json!({
        "memory_ranges": {"data": data},
        "boot_ram": 1,
    });
    serde_json::json!({
        "snapshots": {
            "memory-manager": {
                "snapshots": {},
                "snapshot_data": {"state": manager.to_string()},
            },
            "cpu-manager": {"snapshots": {}, "snapshot_data": null},
        },
        "snapshot_data": null,
    })
    .to_string()
    .into_bytes()
}

#[test]
fn the_saved_ranges_are_read_from_the_memory_managers_state() {
    let ranges = [(0, 3 << 30), (4 << 30, 1 << 30)];
    assert_eq!(saved_ranges(&state(&ranges)), Some(ranges.to_vec()));
    assert_eq!(saved_ranges(&state(&[])), None);
    assert_eq!(saved_ranges(&state(&[(0, 100)])), None, "not page sized");
    assert_eq!(saved_ranges(b"{}"), None);
    assert_eq!(saved_ranges(b"not json"), None);
}

#[test]
fn an_image_a_diff_or_layers_have_a_layout_of_the_saved_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let ranges = [(1 << 30, 2 << 20), (4 << 30, 4 << 20)];
    std::fs::write(dir.path().join(STATE_FILE), state(&ranges)).unwrap();
    let image = dir.path().join(crate::restore::MEMORY_FILE);
    std::fs::File::create(&image)
        .unwrap()
        .set_len(6 << 20)
        .unwrap();
    let whole = manifest();
    let layout = memory_layout_of(&whole, dir.path(), MemoryForm::Image).unwrap();
    assert_eq!(layout.image, "memory-ranges");
    assert_eq!(layout.state, "state.json");
    assert_eq!(layout.page_size, 4096);
    assert_eq!(layout.regions, ranges.to_vec());
    assert_eq!(layout.backend, "cloud-hypervisor");
    assert_eq!(layout.snapshot_format, "cloud-hypervisor-55");
    assert!(memory_layout_of(&whole, dir.path(), MemoryForm::Layered).is_none());
    // An image that does not hold exactly the ranges has no layout.
    std::fs::File::options()
        .write(true)
        .open(&image)
        .unwrap()
        .set_len(5 << 20)
        .unwrap();
    assert!(memory_layout_of(&whole, dir.path(), MemoryForm::Image).is_none());
    // The diff of a held capture after rounds is checked as an image is: its own file, exactly
    // the ranges, though only the pages since the rounds' last set hold data.
    let mut diff = manifest();
    diff.memory_form = MemoryFormText::Diff;
    diff.rounds = 2;
    assert!(memory_layout_of(&diff, dir.path(), MemoryForm::Diff).is_none());
    std::fs::File::options()
        .write(true)
        .open(&image)
        .unwrap()
        .set_len(6 << 20)
        .unwrap();
    let layout = memory_layout_of(&diff, dir.path(), MemoryForm::Diff).unwrap();
    assert_eq!(layout.image, "memory-ranges");
    assert_eq!(layout.state, "state.json");
    assert_eq!(layout.regions, ranges.to_vec());
    assert!(memory_layout_of(&diff, dir.path(), MemoryForm::Image).is_none());
    assert!(memory_layout_of(&whole, dir.path(), MemoryForm::Diff).is_none());
    // A layered checkpoint holds no image of its own.
    std::fs::remove_file(&image).unwrap();
    assert!(memory_layout_of(&diff, dir.path(), MemoryForm::Diff).is_none());
    let mut layered = manifest();
    layered.memory_form = MemoryFormText::Layered;
    let layout = memory_layout_of(&layered, dir.path(), MemoryForm::Layered).unwrap();
    assert_eq!(layout.regions, ranges.to_vec());
    assert!(memory_layout_of(&layered, dir.path(), MemoryForm::Image).is_none());
    // No state, no layout.
    std::fs::remove_file(dir.path().join(STATE_FILE)).unwrap();
    assert!(memory_layout_of(&layered, dir.path(), MemoryForm::Layered).is_none());
}
