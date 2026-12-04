use agentrun_capability::{CapabilityFamily, ProbeOutcome, Prober, Process, Setting};

use super::*;

struct Host(Vec<HostCapability>);

impl Prober for Host {
    fn probe(&self, capability: HostCapability) -> ProbeOutcome {
        if self.0.contains(&capability) {
            ProbeOutcome::present("proved")
        } else {
            ProbeOutcome::absent("not proved")
        }
    }
}

fn decided(present: Vec<HostCapability>, wanted: &[HostCapability]) -> HostCapabilities {
    let wanted: Vec<(HostCapability, Option<Setting>)> =
        wanted.iter().map(|c| (*c, Some(Setting::Auto))).collect();
    HostCapabilities::decide(
        Process::Control,
        &wanted,
        &Host(present),
        &CapabilityFamily::default(),
    )
    .unwrap()
}

const RESIZE: [HostCapability; 5] = [
    HostCapability::FirecrackerVcpuResize,
    HostCapability::FirecrackerMemoryHotplug,
    HostCapability::FirecrackerMemoryUnplug,
    HostCapability::FirecrackerMemoryDevice,
    HostCapability::FirecrackerPmemDevice,
];

#[test]
fn each_decided_feature_is_a_proof() {
    let all = decided(RESIZE.to_vec(), &RESIZE);
    assert_eq!(firecracker_proofs(&all), HostProofs::ALL);
    let none = decided(Vec::new(), &RESIZE);
    assert_eq!(firecracker_proofs(&none), HostProofs::default());
}

#[test]
fn a_shrink_needs_the_grow_too() {
    let unplug_only = decided(vec![HostCapability::FirecrackerMemoryUnplug], &RESIZE);
    let proofs = firecracker_proofs(&unplug_only);
    assert!(!proofs.memory_grow && !proofs.memory_shrink);
    let grow_only = decided(vec![HostCapability::FirecrackerMemoryHotplug], &RESIZE);
    let proofs = firecracker_proofs(&grow_only);
    assert!(proofs.memory_grow && !proofs.memory_shrink);
}

#[test]
fn an_undecided_feature_is_unproved() {
    let nothing = decided(Vec::new(), &[]);
    assert_eq!(firecracker_proofs(&nothing), HostProofs::default());
}
