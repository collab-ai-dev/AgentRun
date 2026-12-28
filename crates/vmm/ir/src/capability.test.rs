use super::*;

#[test]
fn the_rows_state_the_design() {
    let fc = CapabilityMatrix::firecracker(IoEngine::Async);
    assert_eq!(fc.layout_tag, "fc-v1/async");
    assert_eq!(fc.max_virtio_devices, Some(31));
    assert!(!fc.whole_disk_root);
    assert_eq!(fc.restore_modes, [RestoreMode::Mmap]);
    assert_eq!(fc.network, NetworkForm::InheritedTapQueue);
    assert_eq!(fc.adoption, Adoption::OwnerClaim);

    let ch = CapabilityMatrix::cloud_hypervisor();
    assert!(fc.disk_capture && !ch.disk_capture);
    assert!(fc.disk_versions && !ch.disk_versions);
    assert_eq!(ch.layout_tag, "ch-v1");
    assert!(ch.whole_disk_root);
    assert!(ch.vhost_user_fs.available(GuestOs::Linux, false));
    assert!(!ch.vhost_user_fs.available(GuestOs::Windows, true));
    assert_eq!(ch.network, NetworkForm::TapQueueOverApi);
    assert_eq!(ch.guest_block_sizes, GuestBlockSizes::RootFromManifest);

    let sim = CapabilityMatrix::simulated();
    assert_eq!(sim.layout_tag, "sim-v1");
    assert!(sim.in_process && !sim.process_pool);
    assert!(!sim.dirty_tracking && sim.restore_private_map);
    assert_eq!(sim.tools_drive, ToolsDrivePolicy::Ignored);
    assert!(sim.vcpu_resize.available(GuestOs::Linux, false));
    assert!(!sim.cpu_template_catalog);
    // The simulated VMM's disks are the real files of the node's chains.
    assert!(sim.disk_versions);
}

#[test]
fn a_feature_after_its_proof_needs_the_proof() {
    let fc = CapabilityMatrix::firecracker(IoEngine::Sync);
    assert!(!fc.vcpu_resize.available(GuestOs::Linux, false));
    assert!(fc.vcpu_resize.available(GuestOs::Android, true));
    let ch = CapabilityMatrix::cloud_hypervisor();
    assert!(!ch.memory_grow.available(GuestOs::Windows, true));
    assert!(Support::Yes.available(false));
    assert!(!Support::No.available(true));
}

#[test]
fn backend_and_mode_texts() {
    assert_eq!(Backend::CloudHypervisor.to_string(), "cloud-hypervisor");
    assert_eq!(
        serde_json::to_string(&RestoreMode::OnDemand).unwrap(),
        "\"on-demand\""
    );
    assert_eq!(serde_json::to_string(&IoEngine::Sync).unwrap(), "\"sync\"");
}
