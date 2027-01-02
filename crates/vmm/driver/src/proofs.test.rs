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

const PROVED: [HostCapability; 6] = [
    HostCapability::Userfaultfd,
    HostCapability::FirecrackerVcpuResize,
    HostCapability::FirecrackerMemoryHotplug,
    HostCapability::FirecrackerMemoryUnplug,
    HostCapability::FirecrackerMemoryDevice,
    HostCapability::FirecrackerPmemDevice,
];

#[test]
fn each_decided_feature_is_a_proof() {
    let all = decided(PROVED.to_vec(), &PROVED);
    assert_eq!(firecracker_proofs(&all), HostProofs::ALL);
    let none = decided(Vec::new(), &PROVED);
    assert_eq!(firecracker_proofs(&none), HostProofs::default());
}

#[test]
fn a_shrink_needs_the_grow_too() {
    let unplug_only = decided(vec![HostCapability::FirecrackerMemoryUnplug], &PROVED);
    let proofs = firecracker_proofs(&unplug_only);
    assert!(!proofs.memory_grow && !proofs.memory_shrink);
    let grow_only = decided(vec![HostCapability::FirecrackerMemoryHotplug], &PROVED);
    let proofs = firecracker_proofs(&grow_only);
    assert!(proofs.memory_grow && !proofs.memory_shrink);
}

#[test]
fn an_undecided_feature_is_unproved() {
    let nothing = decided(Vec::new(), &[]);
    assert_eq!(firecracker_proofs(&nothing), HostProofs::default());
}

fn facts() -> CloudHypervisorFacts {
    CloudHypervisorFacts {
        vcpu_cgroup_feature: true,
        threaded_cpu: Ok(()),
        kvm_abi: KvmAbiClass::Linux {
            major: 6,
            minor: 8,
            pvm: false,
        },
        memory_grow: true,
        memory_shrink: true,
    }
}

#[test]
fn a_cloud_hypervisor_node_proves_its_vcpu_resize_with_no_vm() {
    let facts = facts();
    let found = facts.vcpu_resize().unwrap();
    assert!(found.contains("Linux 6.8"), "{found}");
    let proofs = cloud_hypervisor_proofs(&facts);
    assert!(proofs.vcpu_cgroup && proofs.memory_grow && proofs.memory_shrink);
    // The backend offers both with no proof: none is claimed here.
    assert!(!proofs.memory_device && !proofs.pmem_over_served_device);
    // The first release that moves a thread by its own write is enough.
    let first = CloudHypervisorFacts {
        kvm_abi: KvmAbiClass::Linux {
            major: VCPU_SELF_MOVE_KERNEL.0,
            minor: VCPU_SELF_MOVE_KERNEL.1,
            pvm: false,
        },
        ..facts
    };
    assert!(first.vcpu_resize().is_ok());
}

#[test]
fn a_cloud_hypervisor_vcpu_resize_needs_the_feature_the_kernel_and_the_threaded_child() {
    let refused = |facts: CloudHypervisorFacts| {
        assert!(!cloud_hypervisor_proofs(&facts).vcpu_cgroup);
        facts.vcpu_resize().unwrap_err()
    };
    let no_feature = CloudHypervisorFacts {
        vcpu_cgroup_feature: false,
        ..facts()
    };
    assert_eq!(refused(no_feature), "the binary does not list vcpu_cgroup");
    let no_kvm = CloudHypervisorFacts {
        kvm_abi: KvmAbiClass::None,
        ..facts()
    };
    assert_eq!(refused(no_kvm), "the host runs no Linux KVM");
    let old = CloudHypervisorFacts {
        kvm_abi: KvmAbiClass::Linux {
            major: 5,
            minor: 15,
            pvm: false,
        },
        ..facts()
    };
    assert_eq!(
        refused(old),
        "Linux 5.15 moves no thread into a threaded cgroup by writing 0 to its cgroup.threads; \
         Linux 6.0 does"
    );
    let no_child = CloudHypervisorFacts {
        threaded_cpu: Err("vms/vcpu-proof: permission denied".to_owned()),
        ..facts()
    };
    assert_eq!(
        refused(no_child),
        "the node's cgroup tree: vms/vcpu-proof: permission denied"
    );
    // The feature is checked first.
    let nothing = CloudHypervisorFacts {
        vcpu_cgroup_feature: false,
        threaded_cpu: Err("none".to_owned()),
        kvm_abi: KvmAbiClass::None,
        ..facts()
    };
    assert_eq!(refused(nothing), "the binary does not list vcpu_cgroup");
}

#[test]
fn a_cloud_hypervisor_shrink_needs_the_grow_too() {
    let shrink_only = CloudHypervisorFacts {
        memory_grow: false,
        memory_shrink: true,
        ..facts()
    };
    let proofs = cloud_hypervisor_proofs(&shrink_only);
    assert!(!proofs.memory_grow && !proofs.memory_shrink);
    assert!(proofs.vcpu_cgroup, "the vCPU resize needs no memory proof");
    let grow_only = CloudHypervisorFacts {
        memory_shrink: false,
        ..facts()
    };
    let proofs = cloud_hypervisor_proofs(&grow_only);
    assert!(proofs.memory_grow && !proofs.memory_shrink);
}

#[test]
fn a_kept_answer_is_read_back_for_its_key_only() {
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("vmm");
    std::fs::write(&binary, b"one").unwrap();
    let key = host_answer_key(&[&binary]).unwrap();
    assert!(key.starts_with(&files_key(&[&binary]).unwrap()));
    let file = dir.path().join("proofs").join("pmem-dax.json");
    let kept = KeptProof {
        key: key.clone(),
        proved: true,
        found: "found".into(),
    };
    keep_answer(&file, &kept).unwrap();
    assert_eq!(kept_answer(&file, &key), Some(kept));
    std::fs::write(&binary, b"another binary").unwrap();
    let replaced = host_answer_key(&[&binary]).unwrap();
    assert_ne!(replaced, key);
    assert!(kept_answer(&file, &replaced).is_none());
    assert!(host_answer_key(&[&dir.path().join("missing")]).is_err());
}

#[test]
fn an_answer_of_one_kind_of_kvm_is_not_taken_for_another() {
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("vmm");
    std::fs::write(&binary, b"one").unwrap();
    // One host kernel holds both modules, and serves its KVM with either.
    let under = |module: &str| {
        let modules = dir.path().join(format!("under-{module}"));
        std::fs::create_dir_all(modules.join(module)).unwrap();
        answer_key_on(&[&binary], &modules).unwrap()
    };
    let (pvm, intel) = (under("kvm_pvm"), under("kvm_intel"));
    assert_ne!(pvm, intel);
    assert_eq!(under("kvm_pvm"), pvm);
    assert_ne!(under("kvm_amd"), intel);
}

#[test]
fn one_pmem_guest_that_fails_fails_the_proof() {
    let dir = std::path::Path::new("proof");
    let held = every_pmem_guest(dir, |dir| Ok(format!("ran in {}", dir.display()))).unwrap();
    assert_eq!(held, "each of 4 guests at once: ran in proof/0");
    let failed = every_pmem_guest(dir, |dir| match dir.ends_with("2") {
        true => Err("the VMM ended".to_owned()),
        false => Ok("ran".to_owned()),
    });
    assert_eq!(failed.unwrap_err(), "the VMM ended");
}
