use agentrun_vmm_ir::test_support::linux_spec;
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
        agent_version: "1.3".to_string(),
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
    assert_eq!(ours.tools.agent_wire, "1.3");
    assert_eq!(
        MemoryForm::from(MemoryFormText::Layered),
        MemoryForm::Layered
    );
}
