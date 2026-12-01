use agentrun_identity::{ProcessEpoch, Uuid};

use super::*;
use crate::plan::{
    BackendFit, BackendProfile, LaunchPlan, MemoryBackend, MemorySources, PlanConditions, Planes,
    Resolution, RootRealization, RootSources, StartKind, plan,
};

fn epoch(n: u8) -> ProcessEpoch {
    let mut bytes = [0u8; 16];
    bytes[0] = n;
    ProcessEpoch::from_uuid(Uuid::from_bytes(bytes))
}

fn facts(max_sandboxes: u64) -> NodeFacts {
    NodeFacts {
        epoch: epoch(1),
        max_sandboxes,
        max_network_slots: max_sandboxes,
        mounts_per_sandbox: 2,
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
        mapping_bound_mib: u64::MAX,
    }
}

fn resolution(mounts: u64) -> Resolution {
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
        mounts,
        guest_memory_mib: 2_048,
    }
}

fn plan_for(node: &NodeFacts, mounts: u64) -> LaunchPlan {
    plan(&resolution(mounts), node, PlanConditions::default())
}

#[test]
fn the_limits_are_one_sandboxes_share_times_max_sandboxes() {
    let limits = HostObjects::limits(&facts(10));
    assert_eq!(limits.get(HostObject::VmmProcesses), 10);
    assert_eq!(limits.get(HostObject::NetworkSlots), 10);
    assert_eq!(limits.get(HostObject::MountSessions), 20);
    assert_eq!(limits.get(HostObject::RealizationPins), 20);
    assert_eq!(limits.get(HostObject::ControlSockets), 20);
    assert_eq!(limits.get(HostObject::HeldDescriptors), 80);
    assert_eq!(limits.get(HostObject::UblkDevices), 20);
    assert_eq!(limits.get(HostObject::UblkQueues), 50);
    assert_eq!(limits.get(HostObject::UblkOutstandingIo), 50 * 64);
    assert_eq!(limits.get(HostObject::BlockWorkerShards), 10);
    assert_eq!(limits.get(HostObject::MergedIndexBytes), 10 << 20);
    assert_eq!(limits.get(HostObject::MemoryBackings), 0);
    assert_eq!(limits.get(HostObject::UffdRegistrations), 0);
    assert_eq!(limits.get(HostObject::FaultPermits), 0);
    assert_eq!(limits.get(HostObject::ObjectPins), 10);
    assert_eq!(limits.get(HostObject::PeerPermits), 40);
}

#[test]
fn a_plane_that_is_off_has_limit_zero() {
    let mut node = facts(10);
    node.planes = Planes::default();
    node.max_network_slots = 0;
    let limits = HostObjects::limits(&node);
    for object in [
        HostObject::NetworkSlots,
        HostObject::UblkDevices,
        HostObject::UblkQueues,
        HostObject::UblkOutstandingIo,
        HostObject::BlockWorkerShards,
        HostObject::MergedIndexBytes,
        HostObject::MemoryBackings,
        HostObject::UffdRegistrations,
        HostObject::FaultPermits,
        HostObject::ObjectPins,
        HostObject::PeerPermits,
    ] {
        assert_eq!(limits.get(object), 0, "{object}");
    }
    assert_eq!(limits.get(HostObject::VmmProcesses), 10);

    let mut pager = facts(10);
    pager.planes.pager = true;
    let limits = HostObjects::limits(&pager);
    assert_eq!(limits.get(HostObject::MemoryBackings), 10);
    assert_eq!(limits.get(HostObject::UffdRegistrations), 10);
    assert_eq!(limits.get(HostObject::FaultPermits), 320);
}

#[test]
fn each_mode_consumes_its_own_objects() {
    let node = facts(10);
    let local = HostObjects::demand(&node, RootMode::LocalDelta, MemoryBacking::Mapped, true, 1);
    assert_eq!(local.get(HostObject::VmmProcesses), 1);
    assert_eq!(local.get(HostObject::NetworkSlots), 1);
    assert_eq!(local.get(HostObject::MountSessions), 1);
    assert_eq!(local.get(HostObject::RealizationPins), 2);
    assert_eq!(local.get(HostObject::ControlSockets), 2);
    assert_eq!(local.get(HostObject::HeldDescriptors), 8);
    assert_eq!(local.get(HostObject::UblkDevices), 0);
    assert_eq!(local.get(HostObject::ObjectPins), 0);
    assert_eq!(local.get(HostObject::PeerPermits), 0);

    let served = HostObjects::demand(&node, RootMode::Served, MemoryBacking::Fresh, false, 0);
    assert_eq!(served.get(HostObject::NetworkSlots), 0);
    assert_eq!(served.get(HostObject::RealizationPins), 0);
    assert_eq!(served.get(HostObject::UblkDevices), 1);
    assert_eq!(served.get(HostObject::UblkQueues), 1);
    assert_eq!(served.get(HostObject::UblkOutstandingIo), 64);
    assert_eq!(served.get(HostObject::BlockWorkerShards), 1);
    assert_eq!(served.get(HostObject::MergedIndexBytes), 1 << 20);
    assert_eq!(served.get(HostObject::ObjectPins), 1);
    assert_eq!(served.get(HostObject::PeerPermits), 4);

    let device = HostObjects::demand(&node, RootMode::LocalDelta, MemoryBacking::Device, false, 0);
    assert_eq!(device.get(HostObject::RealizationPins), 1);
    assert_eq!(device.get(HostObject::UblkDevices), 1);
    assert_eq!(device.get(HostObject::UblkQueues), 4);
    assert_eq!(device.get(HostObject::UblkOutstandingIo), 256);
    assert_eq!(device.get(HostObject::BlockWorkerShards), 0);
    assert_eq!(device.get(HostObject::ObjectPins), 0);

    let paged = HostObjects::demand(&node, RootMode::Served, MemoryBacking::Pager, false, 0);
    assert_eq!(paged.get(HostObject::MemoryBackings), 1);
    assert_eq!(paged.get(HostObject::UffdRegistrations), 1);
    assert_eq!(paged.get(HostObject::FaultPermits), 32);
    assert_eq!(paged.get(HostObject::ObjectPins), 1);
}

#[test]
fn admission_records_a_fitting_candidate_and_release_subtracts_it_once() {
    let node = facts(2);
    let mut ledger = LaunchLedger::new(node);
    let plan = plan_for(&node, 1);
    let candidate = plan.top().unwrap();
    let lease = ledger.admit(candidate).unwrap();
    assert_eq!(ledger.committed(), *candidate.demand());
    assert_eq!(ledger.lease(lease), Some(*candidate.demand()));
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger.release(lease), Some(*candidate.demand()));
    assert_eq!(ledger.release(lease), None);
    assert!(ledger.committed().is_zero());
    assert!(ledger.is_empty());
}

#[test]
fn admission_fits_exactly_at_the_limit_and_refuses_the_next_with_the_shortfall() {
    let node = facts(2);
    let mut ledger = LaunchLedger::new(node);
    let plan = plan_for(&node, 0);
    let candidate = plan.top().unwrap();
    ledger.admit(candidate).unwrap();
    ledger.admit(candidate).unwrap();
    let before = ledger.committed();
    let refusal = ledger.admit(candidate).unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::CapacityUnavailable);
    assert_eq!(
        refusal.detail(),
        "LEDGER_EXHAUSTED: vmm_processes asked 1, left 0"
    );
    assert_eq!(ledger.committed(), before);
    assert_eq!(ledger.len(), 2);
}

#[test]
fn a_candidate_planned_under_other_facts_is_refused() {
    let node = facts(2);
    let mut other = node;
    other.epoch = epoch(2);
    let mut ledger = LaunchLedger::new(other);
    let plan = plan_for(&node, 0);
    let refusal = ledger.admit(plan.top().unwrap()).unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::NodeFault);
    assert!(refusal.detail().starts_with(BINDINGS_MISMATCH));
    assert!(ledger.is_empty());
    assert_eq!(ledger.facts().epoch, epoch(2));
}

#[test]
fn a_served_plan_is_refused_by_a_ledger_whose_device_plane_is_off() {
    // The plan was made under facts that serve disks; the ledger holds the same epoch with
    // the plane off, so the candidate cannot fit: refused, never recorded.
    let node = facts(2);
    let mut off = node;
    off.planes.disks_served = false;
    let mut ledger = LaunchLedger::new(off);
    let plan = plan_for(&node, 0);
    let served = plan
        .candidates()
        .iter()
        .find(|candidate| candidate.root() == RootMode::Served)
        .unwrap();
    let refusal = ledger.admit(served).unwrap_err();
    assert!(
        refusal
            .detail()
            .starts_with("LEDGER_EXHAUSTED: block_worker_shards"),
        "{refusal}"
    );
    assert_eq!(ledger.limits().get(HostObject::BlockWorkerShards), 0);
}

#[test]
fn vector_arithmetic_and_debug() {
    let a = HostObjects::ZERO.with(HostObject::UblkQueues, 3);
    let b = HostObjects::ZERO.with(HostObject::UblkQueues, 5);
    assert_eq!(a.checked_add(&b).unwrap().get(HostObject::UblkQueues), 8);
    assert_eq!(a.saturating_sub(&b), HostObjects::ZERO);
    assert!(a.fits_within(&b));
    assert!(!b.fits_within(&a));
    let max = HostObjects::ZERO.with(HostObject::UblkQueues, u64::MAX);
    assert!(max.checked_add(&a).is_none());
    assert_eq!(format!("{a:?}"), "{\"ublk_queues\": 3}");
    let shortfall = b.shortfall(&a).unwrap();
    assert_eq!(shortfall.to_string(), "ublk_queues asked 5, left 3");
    let names: Vec<_> = HostObject::ALL.iter().map(|o| o.as_str()).collect();
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), names.len());
}
