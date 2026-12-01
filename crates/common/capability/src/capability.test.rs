use super::*;

#[test]
fn every_capability_is_listed_once_in_label_order() {
    assert_eq!(HostCapability::ALL.len(), HostCapability::CARDINALITY);
    for (index, capability) in HostCapability::ALL.iter().enumerate() {
        assert_eq!(capability.index(), index, "{capability:?}");
    }
}

#[test]
fn names_are_the_matrix_names() {
    let expected = [
        (C::Kvm, "kvm"),
        (C::VhostVsock, "vhost_vsock"),
        (C::VmmAccounts, "vmm_accounts"),
        (C::CloudHypervisor, "cloud_hypervisor"),
        (C::FirecrackerTapQueue, "firecracker_tap_queue"),
        (C::FirecrackerVmAhead, "firecracker_vm_ahead"),
        (C::CgroupV2, "cgroup_v2"),
        (C::CloneIntoCgroup, "clone_into_cgroup"),
        (C::ErofsUtils, "erofs_utils"),
        (C::NfTablesDestroy, "nf_tables_destroy"),
        (C::IpForwarding, "ip_forwarding"),
        (C::LocalBindDetection, "local_bind_detection"),
        (C::FirecrackerIoUring, "firecracker_io_uring"),
        (C::FirecrackerDirectIo, "firecracker_direct_io"),
        (C::Userfaultfd, "userfaultfd"),
        (C::UblkWorkerRecovery, "ublk_worker_recovery"),
        (C::UblkBatchIo, "ublk_batch_io"),
        (C::Cachestat, "cachestat"),
        (C::KvmTscControl, "kvm_tsc_control"),
        (C::Openat2, "openat2"),
        (C::Clone3, "clone3"),
    ];
    for (capability, name) in expected {
        assert_eq!(capability.as_str(), name);
        assert_eq!(capability.to_string(), name);
        assert_eq!(HostCapability::from_name(name), Some(capability));
    }
    assert_eq!(HostCapability::from_name("kvm2"), None);
    assert_eq!(HostCapability::NAMES, &["capability"]);
    assert_eq!(Process::NAMES, &["process"]);
    assert_eq!(Process::Egress.to_string(), "egress");
}

#[test]
fn every_spec_names_its_capability_a_process_a_probe_and_a_fallback() {
    for &capability in HostCapability::ALL {
        let spec = capability.spec();
        assert_eq!(spec.capability, capability);
        assert!(!spec.processes.is_empty(), "{capability}");
        assert!(!spec.probe.is_empty(), "{capability}");
        assert!(!spec.without.is_empty(), "{capability}");
        match spec.kind {
            CapabilityKind::Required => assert_eq!(spec.default_setting(), None),
            CapabilityKind::Optional { default, .. } => {
                assert_eq!(spec.default_setting(), Some(default));
            }
            CapabilityKind::Automatic => assert_eq!(spec.default_setting(), None),
        }
        if spec.condition.is_some() {
            assert_eq!(spec.kind, CapabilityKind::Required, "{capability}");
        }
    }
}

#[test]
fn the_matrix_kinds_and_defaults_hold() {
    assert_eq!(C::Landlock.spec().kind, CapabilityKind::Required);
    assert_eq!(
        C::ProcessLandlock.spec().kind,
        CapabilityKind::Optional {
            setting: Some("node.landlock"),
            default: Setting::Off,
        }
    );
    assert_eq!(
        C::ProcessLandlock.spec().processes,
        &[Process::Network, Process::Remote, Process::Egress]
    );
    assert_eq!(C::Userfaultfd.spec().default_setting(), Some(Setting::Off));
    assert_eq!(C::UblkBatchIo.spec().default_setting(), Some(Setting::Off));
    assert_eq!(
        C::FirecrackerDirectIo.spec().default_setting(),
        Some(Setting::On)
    );
    assert_eq!(
        C::FirecrackerDiscard.spec().default_setting(),
        Some(Setting::On)
    );
    assert_eq!(
        C::FirecrackerIoUring.spec().default_setting(),
        Some(Setting::Auto)
    );
    assert_eq!(C::KvmTscControl.spec().kind, CapabilityKind::Automatic);
    assert_eq!(
        C::Ublk.spec().condition,
        Some("where the node serves a device")
    );
    assert_eq!(C::Tun.spec().condition, Some("with native networking"));
    assert_eq!(C::LocalBindDetection.spec().processes, &[Process::Network]);
    assert_eq!(C::FirecrackerMemoryRuns.spec().source, ProbeSource::Proof);
    assert_eq!(C::Kvm.spec().source, ProbeSource::Kernel);
    assert_eq!(C::Firecracker.spec().source, ProbeSource::Binary);
    assert_eq!(
        C::FirecrackerPagemap.spec().source,
        ProbeSource::KernelAndProof
    );
    assert_eq!(CapabilityKind::Automatic.as_str(), "automatic");
}

#[test]
fn each_process_uses_its_own_capabilities() {
    let remote: Vec<_> = HostCapability::used_by(Process::Remote).collect();
    assert_eq!(
        remote,
        vec![
            C::Ublk,
            C::ProcessLandlock,
            C::UblkWorkerRecovery,
            C::UblkUserCopy,
            C::UblkUpdateSize,
            C::UblkBatchIo,
            C::Cachestat,
        ]
    );
    let network: Vec<_> = HostCapability::used_by(Process::Network).collect();
    assert_eq!(network, vec![C::LocalBindDetection, C::ProcessLandlock]);
    let egress: Vec<_> = HostCapability::used_by(Process::Egress).collect();
    assert_eq!(egress, vec![C::ProcessLandlock]);
    let control = HostCapability::used_by(Process::Control).count();
    assert_eq!(
        control + remote.len() + network.len() + egress.len() - 2,
        HostCapability::ALL.len()
    );
}

#[test]
fn capabilities_and_processes_serialize_as_their_names() {
    assert_eq!(
        serde_json::to_string(&C::UblkUserCopy).unwrap(),
        "\"ublk_user_copy\""
    );
    assert_eq!(
        serde_json::to_string(&Process::Remote).unwrap(),
        "\"remote\""
    );
}
