use agentrun_vmm_ir::test_support::linux_spec;
use agentrun_vmm_ir::{HostPath, KvmAbiClass, Root, RootBacking};

use super::*;

fn manifest(description: &VmDescription) -> CheckpointManifest {
    CheckpointManifest {
        schema_version: SCHEMA_VERSION,
        backend: BACKEND.into(),
        format_key: RestoreFormatKey::firecracker(
            IoEngine::Sync,
            KvmAbiClass::Linux {
                major: 6,
                minor: 8,
                pvm: false,
            },
            14,
            0,
        )
        .unwrap(),
        snapshot_format: SNAPSHOT_FORMAT.into(),
        snapshot_mode: SNAPSHOT_MODE.into(),
        architecture: GuestArch::X86_64,
        page_size: 4096,
        template: "tpl".into(),
        agent_version: "1.3".into(),
        network_adapter_profile_version: 1,
        io_engine: IoEngine::Sync,
        track_dirty_pages: true,
        state_path: STATE_FILE.into(),
        state_size: 10,
        memory_path: MEMORY_FILE.into(),
        memory_size: 2 << 30,
        memory_form: MemoryForm::Diff,
        node_local: None,
        remote_base: false,
        discarded: vec![[0, 4096]],
        rounds: 0,
        writable_rootfs: Some(WritableRootfs::File {
            path: "/c/x.d1.cow".into(),
            size: 1 << 30,
            node_local: None,
        }),
        writable_disks: Vec::new(),
        scratch: Vec::new(),
        spec: CheckpointManifest::spec_of(description).unwrap(),
    }
}

#[test]
fn a_manifest_round_trips_through_a_directory() {
    let dir = tempfile::tempdir().unwrap();
    let description = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    let written = manifest(&description);
    written.write(dir.path()).unwrap();
    let read = CheckpointManifest::read(dir.path()).unwrap().unwrap();
    assert_eq!(read, written);
    assert_eq!(read.description().unwrap(), description);
    assert!(
        CheckpointManifest::read(&dir.path().join("none"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn defaults_are_left_out_and_unknown_fields_refused() {
    let description = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    let bytes = manifest(&description).encode().unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(!text.contains("remote_base") && !text.contains("\"rounds\""));
    let mut value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    value["surprise"] = serde_json::json!(1);
    assert!(CheckpointManifest::decode(&serde_json::to_vec(&value).unwrap()).is_err());
}

#[test]
fn a_device_roots_path_is_the_sentinel() {
    let mut spec = linux_spec("/d").unwrap();
    spec.root = Root::Block {
        layout: agentrun_vmm_ir::RootLayout::OverlayUpper,
        backing: RootBacking::DeviceUnderWriter {
            device: HostPath::new("/run/vms/fc-1/lower.dev").unwrap(),
            writer: HostPath::new("/d/drive-1.cow").unwrap(),
            size_bytes: 1 << 30,
        },
        block_size: agentrun_vmm_ir::BlockSize::B4096,
    };
    let description = VmDescription::new(spec).unwrap();
    let spec = CheckpointManifest::spec_of(&description).unwrap();
    assert_eq!(
        spec.pointer("/root/backing/device").unwrap(),
        DEVICE_BASE_SENTINEL
    );
    let read = manifest(&description).description().unwrap();
    let Root::Block {
        backing: RootBacking::DeviceUnderWriter { device, .. },
        ..
    } = &read.spec().root
    else {
        panic!("{:?}", read.spec().root)
    };
    assert_eq!(device.as_str(), "/__agentrun_device_base__");
}

#[test]
fn the_checks_refuse_what_breaks_a_rule() {
    let description = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    let mut bad = manifest(&description);
    bad.schema_version = 3;
    assert!(bad.check().is_err());
    let mut bad = manifest(&description);
    bad.discarded = vec![[4096, 4096]];
    assert!(bad.check().is_err());
    let mut bad = manifest(&description);
    bad.discarded = vec![[8192, 12288], [0, 4096]];
    assert!(bad.check().is_err());
    let mut bad = manifest(&description);
    bad.remote_base = true;
    assert!(bad.check().is_err());
    let mut bad = manifest(&description);
    bad.backend = "cloud-hypervisor".into();
    assert!(bad.check().is_err());
}

#[test]
fn only_a_checkpoint_holding_every_page_in_its_own_file_has_a_memory_image() {
    let description = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    let layout = crate::memory_layout::MemoryLayout::of(&description).unwrap();
    let mut whole = manifest(&description);
    whole.memory_form = MemoryForm::Image;
    whole.memory_size = layout.image_bytes;
    let image = memory_image_of(&whole).unwrap();
    assert_eq!(image.image, MEMORY_FILE);
    assert_eq!(image.state, STATE_FILE);
    assert_eq!(image.page_size, 4096);
    assert_eq!(
        image.regions.iter().map(|(_, len)| len).sum::<u64>(),
        layout.image_bytes
    );
    assert_eq!(image.backend, BACKEND);
    assert_eq!(image.snapshot_format, SNAPSHOT_FORMAT);
    // A diff, a file of another size, and a file outside the directory have none.
    assert!(memory_image_of(&manifest(&description)).is_none());
    let mut short = whole.clone();
    short.memory_size -= 4096;
    assert!(memory_image_of(&short).is_none());
    let mut outside = whole;
    outside.memory_path = "/elsewhere/memory".into();
    assert!(memory_image_of(&outside).is_none());
}

#[test]
fn a_checkpoint_of_layers_has_the_layout_of_its_base() {
    let description = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    let layout = crate::memory_layout::MemoryLayout::of(&description).unwrap();
    let mut layered = manifest(&description);
    layered.memory_form = MemoryForm::Layered;
    layered.memory_size = layout.image_bytes;
    layered.memory_path = "/node/vms/a/memory.base".into();
    let image = memory_layers_of(&layered).unwrap();
    assert_eq!(image.image, "/node/vms/a/memory.base");
    assert_eq!(image.state, STATE_FILE);
    assert_eq!(
        image.regions.iter().map(|(_, len)| len).sum::<u64>(),
        layout.image_bytes
    );
    // It is no image; an image and a diff have no layers.
    assert!(memory_image_of(&layered).is_none());
    let mut whole = layered.clone();
    whole.memory_form = MemoryForm::Image;
    whole.memory_path = MEMORY_FILE.into();
    assert!(memory_layers_of(&whole).is_none());
    assert!(memory_layers_of(&manifest(&description)).is_none());
}

#[test]
fn a_checkpoint_of_a_diff_in_its_own_file_has_the_layout_of_an_image() {
    let description = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    let layout = crate::memory_layout::MemoryLayout::of(&description).unwrap();
    let mut diff = manifest(&description);
    diff.memory_form = MemoryForm::Diff;
    diff.memory_size = layout.image_bytes;
    diff.memory_path = MEMORY_FILE.into();
    let image = memory_diff_of(&diff).unwrap();
    assert_eq!(image.image, MEMORY_FILE);
    assert_eq!(
        image.regions.iter().map(|(_, len)| len).sum::<u64>(),
        layout.image_bytes
    );
    // An image and layers are no diff; a diff named outside the directory has none.
    assert!(memory_image_of(&diff).is_none());
    assert!(memory_layers_of(&diff).is_none());
    let mut outside = diff.clone();
    outside.memory_path = "/elsewhere/memory".into();
    assert!(memory_diff_of(&outside).is_none());
    let mut whole = diff;
    whole.memory_form = MemoryForm::Image;
    assert!(memory_diff_of(&whole).is_none());
}

#[test]
fn a_restore_never_maps_its_checkpoint_s_own_diff() {
    let dir = tempfile::tempdir().unwrap();
    let description = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    let mut diff = manifest(&description);
    diff.memory_form = MemoryForm::Diff;
    diff.rounds = 2;
    let own = dir.path().join(MEMORY_FILE);
    std::fs::write(&own, b"pages").unwrap();
    // By its name, and by a second name of the same file.
    assert!(maps_own_diff(&diff, dir.path(), &own));
    let linked = dir.path().join("linked");
    std::fs::hard_link(&own, &linked).unwrap();
    assert!(maps_own_diff(&diff, dir.path(), &linked));
    // A flat image decoded over the chain is another file.
    let flat = dir.path().join("flat");
    std::fs::write(&flat, b"pages").unwrap();
    assert!(!maps_own_diff(&diff, dir.path(), &flat));
    assert!(!maps_own_diff(
        &diff,
        dir.path(),
        &dir.path().join("absent")
    ));
    // An image or a base of layers is mapped as it is.
    let mut image = diff.clone();
    image.memory_form = MemoryForm::Image;
    assert!(!maps_own_diff(&image, dir.path(), &own));
    let mut layered = diff;
    layered.memory_form = MemoryForm::Layered;
    assert!(!maps_own_diff(&layered, dir.path(), &own));
}
