use agentrun_identity::Uuid;

use super::*;
use crate::ownership::HostObject;

fn epoch(n: u8) -> ProcessEpoch {
    let mut bytes = [0u8; 16];
    bytes[0] = n;
    ProcessEpoch::from_uuid(Uuid::from_bytes(bytes))
}

pub(crate) fn facts() -> NodeFacts {
    NodeFacts {
        epoch: epoch(1),
        max_sandboxes: 4,
        max_network_slots: 4,
        mounts_per_sandbox: 16,
        planes: Planes {
            disks_served: true,
            memory_device: true,
            pager: false,
            peer_transport: true,
        },
        profile: BackendProfile {
            sockets_per_vm: 2,
            descriptors_per_vm: 8,
            disk_device_queues: 1,
            memory_device_queues: 4,
            queue_depth: 64,
            largest_merged_index_bytes: 1 << 20,
            fault_permits: 32,
            peer_permits: 4,
        },
        mapping_bound_mib: 227 * 1_024,
    }
}

fn restore() -> Resolution {
    Resolution {
        start: StartKind::Restore,
        root: RootSources {
            local: true,
            served: true,
            sealed_chain: true,
        },
        memory: MemorySources {
            mapped: true,
            device: true,
            pager: false,
        },
        accepted_roots: vec![RootRealization::Served, RootRealization::Assembled],
        accepted_memory: vec![MemoryBackend::Device],
        backend: BackendFit::Qualified,
        native_network: true,
        mounts: 1,
        guest_memory_mib: 2_048,
    }
}

fn boot() -> Resolution {
    Resolution {
        start: StartKind::Boot,
        memory: MemorySources::default(),
        ..restore()
    }
}

fn shapes(plan: &LaunchPlan) -> Vec<(RootMode, MemoryBacking)> {
    plan.candidates()
        .iter()
        .map(|candidate| (candidate.root(), candidate.memory()))
        .collect()
}

fn has(plan: &LaunchPlan, dimension: Dimension, reason: RejectionReason) -> bool {
    plan.rejections().contains(&Rejection { dimension, reason })
}

#[test]
fn a_local_root_ranks_before_a_served_one_and_mapped_memory_before_a_device() {
    let plan = plan(&restore(), &facts(), PlanConditions::default());
    assert_eq!(
        shapes(&plan),
        [
            (RootMode::LocalDelta, MemoryBacking::Mapped),
            (RootMode::LocalDelta, MemoryBacking::Device),
            (RootMode::Served, MemoryBacking::Mapped),
            (RootMode::Served, MemoryBacking::Device),
        ]
    );
    let top = plan.top().unwrap();
    assert_eq!(top.root(), RootMode::LocalDelta);
    assert_eq!(top.memory(), MemoryBacking::Mapped);
    assert_eq!(top.bindings(), epoch(1));
    assert!(top.native_network());
    assert_eq!(top.mounts(), 1);
    // A start that does not accept the pager does not weigh it.
    assert!(plan.rejections().is_empty());
    // One that accepts it finds it off: no plan takes it.
    let mut pager = restore();
    pager.accepted_memory.push(MemoryBackend::Pager);
    pager.memory.pager = true;
    let plan = super::plan(&pager, &facts(), PlanConditions::default());
    assert_eq!(plan.candidates().len(), 4);
    assert!(has(
        &plan,
        Dimension::Memory(MemoryBacking::Pager),
        RejectionReason::PagerOff
    ));
    // With the pager on it ranks last.
    let mut node = facts();
    node.planes.pager = true;
    let plan = super::plan(&pager, &node, PlanConditions::default());
    assert_eq!(
        shapes(&plan).last(),
        Some(&(RootMode::Served, MemoryBacking::Pager))
    );
    assert_eq!(plan.candidates().len(), 6);
    pager.memory.pager = false;
    let plan = super::plan(&pager, &node, PlanConditions::default());
    assert!(has(
        &plan,
        Dimension::Memory(MemoryBacking::Pager),
        RejectionReason::NotOffered
    ));
}

#[test]
fn a_boot_plans_fresh_memory_over_each_root() {
    let plan = plan(&boot(), &facts(), PlanConditions::default());
    assert_eq!(
        shapes(&plan),
        [
            (RootMode::LocalDelta, MemoryBacking::Fresh),
            (RootMode::Served, MemoryBacking::Fresh),
        ]
    );
    // A boot over a served root with no sealed chain is fine: only a restore needs one.
    let mut unsealed = boot();
    unsealed.root.sealed_chain = false;
    unsealed.root.local = false;
    let plan = super::plan(&unsealed, &facts(), PlanConditions::default());
    assert_eq!(shapes(&plan), [(RootMode::Served, MemoryBacking::Fresh)]);
    assert!(has(
        &plan,
        Dimension::Root(RootMode::LocalDelta),
        RejectionReason::RootAbsent
    ));
}

#[test]
fn a_restore_without_a_sealed_chain_takes_no_served_root() {
    let mut resolution = restore();
    resolution.root.sealed_chain = false;
    let plan = plan(&resolution, &facts(), PlanConditions::default());
    assert!(
        plan.candidates()
            .iter()
            .all(|candidate| candidate.root() == RootMode::LocalDelta)
    );
    assert!(has(
        &plan,
        Dimension::Root(RootMode::Served),
        RejectionReason::ServedRootWithoutSealedChain
    ));
}

#[test]
fn a_node_that_serves_no_disks_plans_local_roots_only() {
    let mut node = facts();
    node.planes.disks_served = false;
    let plan = plan(&restore(), &node, PlanConditions::default());
    assert!(has(
        &plan,
        Dimension::Root(RootMode::Served),
        RejectionReason::DisksNotServed
    ));
    assert_eq!(plan.candidates().len(), 2);
}

#[test]
fn a_remote_process_that_is_not_serving_withdraws_its_devices() {
    let conditions = PlanConditions {
        remote_serving: false,
        device_room_low: false,
    };
    let plan = plan(&restore(), &facts(), conditions);
    assert_eq!(
        shapes(&plan),
        [(RootMode::LocalDelta, MemoryBacking::Mapped)]
    );
    assert!(has(
        &plan,
        Dimension::Root(RootMode::Served),
        RejectionReason::RemoteWithdrawn
    ));
    assert!(has(
        &plan,
        Dimension::Memory(MemoryBacking::Device),
        RejectionReason::RemoteMemoryNotQualified
    ));
}

#[test]
fn low_device_room_rejects_every_device() {
    let conditions = PlanConditions {
        remote_serving: true,
        device_room_low: true,
    };
    let plan = plan(&restore(), &facts(), conditions);
    assert_eq!(
        shapes(&plan),
        [(RootMode::LocalDelta, MemoryBacking::Mapped)]
    );
    assert!(has(
        &plan,
        Dimension::Memory(MemoryBacking::Device),
        RejectionReason::NoDeviceRoom
    ));
    assert!(has(
        &plan,
        Dimension::Root(RootMode::Served),
        RejectionReason::NoDeviceRoom
    ));
}

#[test]
fn the_request_bounds_the_roots_and_memory_backends() {
    let mut resolution = restore();
    resolution.accepted_roots = vec![RootRealization::Served];
    resolution.accepted_memory = Vec::new();
    let plan = plan(&resolution, &facts(), PlanConditions::default());
    assert_eq!(shapes(&plan), [(RootMode::Served, MemoryBacking::Mapped)]);
    assert!(has(
        &plan,
        Dimension::Root(RootMode::LocalDelta),
        RejectionReason::RootNotAccepted
    ));
    assert!(has(
        &plan,
        Dimension::Memory(MemoryBacking::Device),
        RejectionReason::MemoryBackendNotAllowed
    ));
}

#[test]
fn a_whole_start_rejection_leaves_no_candidate() {
    let mut not_qualified = restore();
    not_qualified.backend = BackendFit::NotQualified("restore format fc-v2".into());
    let plan = plan(&not_qualified, &facts(), PlanConditions::default());
    assert!(plan.candidates().is_empty());
    let refusal = plan.top().unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::NodeInfeasible);
    assert_eq!(
        refusal.detail(),
        "no launch plan for this request: backend: backend not qualified: restore format fc-v2"
    );
    assert_eq!(refusal.subject(), None);

    let mut no_network = facts();
    no_network.max_network_slots = 0;
    let plan = super::plan(&restore(), &no_network, PlanConditions::default());
    assert!(plan.candidates().is_empty());
    assert!(has(
        &plan,
        Dimension::Network,
        RejectionReason::NativeNetworkOff
    ));
    let mut no_slot = restore();
    no_slot.native_network = false;
    assert!(
        super::plan(&no_slot, &no_network, PlanConditions::default())
            .top()
            .is_ok()
    );

    let mut mounts = restore();
    mounts.mounts = 17;
    let plan = super::plan(&mounts, &facts(), PlanConditions::default());
    assert!(has(
        &plan,
        Dimension::Mounts,
        RejectionReason::TooManyMounts
    ));
    mounts.mounts = 16;
    assert!(
        super::plan(&mounts, &facts(), PlanConditions::default())
            .top()
            .is_ok()
    );
}

#[test]
fn a_guest_past_the_mapping_bound_is_refused() {
    let mut resolution = restore();
    resolution.guest_memory_mib = facts().mapping_bound_mib + 1;
    let plan = plan(&resolution, &facts(), PlanConditions::default());
    assert!(plan.candidates().is_empty());
    assert!(has(
        &plan,
        Dimension::Memory(MemoryBacking::Mapped),
        RejectionReason::PastMappingBound
    ));
    resolution.guest_memory_mib = facts().mapping_bound_mib;
    assert!(
        super::plan(&resolution, &facts(), PlanConditions::default())
            .top()
            .is_ok()
    );
}

#[test]
fn the_refusal_names_the_memory_backend_when_only_remote_memory_is_missing() {
    // No local memory, and the device not qualified here: another node may serve it.
    let mut resolution = restore();
    resolution.memory.mapped = false;
    resolution.accepted_memory = vec![MemoryBackend::Pager, MemoryBackend::Device];
    let mut node = facts();
    node.planes.memory_device = false;
    let plan = plan(&resolution, &node, PlanConditions::default());
    assert!(plan.candidates().is_empty());
    let refusal = plan.refusal();
    assert_eq!(refusal.code(), RefusalCode::NodeInfeasible);
    assert_eq!(
        refusal.subject(),
        Some(&RefusalSubject::MemoryBackend("device".into()))
    );
    assert!(refusal.detail().starts_with(NO_LAUNCH_PLAN));
    assert!(
        refusal
            .detail()
            .contains("device memory: memory device not qualified")
    );
    assert!(
        refusal
            .detail()
            .contains("mapped memory: no local memory source")
    );
    assert!(refusal.detail().contains("pager memory: the pager is off"));
}

#[test]
fn the_refusal_names_the_memory_backend_when_the_request_allows_none_here() {
    let mut resolution = restore();
    resolution.memory.mapped = false;
    resolution.accepted_memory = vec![MemoryBackend::Device];
    let mut node = facts();
    node.planes.memory_device = false;
    let plan = plan(&resolution, &node, PlanConditions::default());
    assert_eq!(
        plan.refusal().subject(),
        Some(&RefusalSubject::MemoryBackend("device".into()))
    );
    // A withdrawn remote process is remote memory not qualified: the same subject.
    let plan = super::plan(
        &resolution,
        &facts(),
        PlanConditions {
            remote_serving: false,
            device_room_low: false,
        },
    );
    assert_eq!(
        plan.refusal().subject(),
        Some(&RefusalSubject::MemoryBackend("device".into()))
    );
}

#[test]
fn no_subject_where_a_device_rejection_names_another_reason() {
    let mut resolution = restore();
    resolution.memory.mapped = false;
    // No device room: not a backend the node lacks, so the scheduler remembers the workload.
    let plan = plan(
        &resolution,
        &facts(),
        PlanConditions {
            remote_serving: true,
            device_room_low: true,
        },
    );
    assert!(plan.candidates().is_empty());
    assert_eq!(plan.refusal().subject(), None);

    // The device not offered for this checkpoint.
    let mut not_offered = resolution.clone();
    not_offered.memory.device = false;
    let plan = super::plan(&not_offered, &facts(), PlanConditions::default());
    assert_eq!(plan.refusal().subject(), None);
}

#[test]
fn no_subject_without_a_local_memory_rejection() {
    // Local memory is fine; the roots are what fail.
    let mut resolution = restore();
    resolution.root.local = false;
    resolution.root.served = false;
    let mut node = facts();
    node.planes.memory_device = false;
    let plan = plan(&resolution, &node, PlanConditions::default());
    assert!(plan.candidates().is_empty());
    assert_eq!(plan.refusal().subject(), None);
}

#[test]
fn a_request_of_the_pager_alone_names_no_subject() {
    let mut resolution = restore();
    resolution.memory.mapped = false;
    resolution.accepted_memory = vec![MemoryBackend::Pager];
    let plan = plan(&resolution, &facts(), PlanConditions::default());
    assert!(plan.candidates().is_empty());
    // Every remote rejection names the backend, but the list less the pager is empty.
    assert_eq!(plan.refusal().subject(), None);
}

#[test]
fn a_boot_with_no_plan_names_no_subject() {
    let mut resolution = boot();
    resolution.root.local = false;
    resolution.root.served = false;
    let plan = plan(&resolution, &facts(), PlanConditions::default());
    let refusal = plan.top().unwrap_err();
    assert_eq!(refusal.subject(), None);
    assert_eq!(
        refusal.detail(),
        "no launch plan for this request: local_delta root: nothing to build it from; \
         served root: nothing to build it from"
    );
}

#[test]
fn a_candidate_carries_the_host_objects_it_consumes() {
    let plan = plan(&restore(), &facts(), PlanConditions::default());
    let local = plan.candidates()[0];
    assert_eq!(local.demand().get(HostObject::UblkDevices), 0);
    assert_eq!(local.demand().get(HostObject::RealizationPins), 2);
    assert_eq!(local.demand().get(HostObject::PeerPermits), 0);
    let served_device = plan.candidates()[3];
    assert_eq!(served_device.demand().get(HostObject::UblkDevices), 2);
    assert_eq!(served_device.demand().get(HostObject::UblkQueues), 5);
    assert_eq!(served_device.demand().get(HostObject::PeerPermits), 4);
}

#[test]
fn a_plan_input_that_has_gone_is_a_retryable_node_fault() {
    let refusal = plan_input_gone("the decoded image");
    assert_eq!(refusal.code(), RefusalCode::NodeFault);
    assert!(refusal.code().is_retryable());
    assert!(refusal.detail().contains("the decoded image"));
}

#[test]
fn texts_are_stable() {
    assert_eq!(RootMode::LocalDelta.as_str(), "local_delta");
    assert_eq!(RootMode::Served.as_str(), "served");
    assert_eq!(
        RootMode::LocalDelta.realization(),
        RootRealization::Assembled
    );
    assert_eq!(RootMode::Served.realization(), RootRealization::Served);
    assert_eq!(RootRealization::Assembled.as_str(), "assembled");
    assert_eq!(MemoryBackend::Device.as_str(), "device");
    assert_eq!(MemoryBackend::Pager.as_str(), "pager");
    assert_eq!(MemoryBacking::Device.backend(), Some(MemoryBackend::Device));
    assert_eq!(MemoryBacking::Pager.backend(), Some(MemoryBackend::Pager));
    assert_eq!(MemoryBacking::Mapped.backend(), None);
    assert_eq!(MemoryBacking::Fresh.as_str(), "fresh");
    assert_eq!(Dimension::Backend.to_string(), "backend");
}

#[test]
fn planes_follow_the_backends_capabilities_and_the_hosts_proofs() {
    use agentrun_vmm_ir::{CapabilityMatrix, HostProofs, IoEngine};
    let remote = RemotePlanes {
        block_devices: true,
        memory_devices: true,
        pager: false,
        peer_transport: true,
    };
    let firecracker = CapabilityMatrix::firecracker(IoEngine::Async);
    let unproved = Planes::of(&firecracker, &HostProofs::default(), remote);
    assert!(unproved.disks_served);
    assert!(
        !unproved.memory_device,
        "Firecracker's memory device needs its proof"
    );
    assert!(unproved.peer_transport);
    let proved = Planes::of(&firecracker, &HostProofs::ALL, remote);
    assert!(proved.memory_device);
    let cloud_hv = Planes::of(
        &CapabilityMatrix::cloud_hypervisor(),
        &HostProofs::default(),
        remote,
    );
    assert!(cloud_hv.memory_device);
    let simulated = Planes::of(&CapabilityMatrix::simulated(), &HostProofs::ALL, remote);
    assert!(simulated.disks_served);
    assert!(!simulated.memory_device);
    // An R1 node runs no remote process: nothing is served.
    let r1 = Planes::of(&firecracker, &HostProofs::ALL, RemotePlanes::default());
    assert_eq!(r1, Planes::default());
}
