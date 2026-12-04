use std::path::PathBuf;

use agentrun_domain::SandboxClass;
use agentrun_identity::BackendKind;
use agentrun_vmm_ir::test_support::{linux_spec, networked_spec};

use super::*;
use crate::jail::cgroup::CpuShare;

fn inputs<'a>(system: &'a Path, tree: &'a CgroupTree, abi: u32) -> JailInputs<'a> {
    JailInputs {
        system_dir: system,
        backend_id: BackendId::new(BackendKind::Firecracker, 9, 1).unwrap(),
        cgroups: tree,
        account: account::AccountConfig {
            base: account::DEFAULT_ACCOUNT_BASE,
            group_gid: 990,
            kvm_gid: 36,
            core_dumps: false,
        },
        landlock_abi: abi,
        ruleset: RulesetInputs {
            vmm_binary: PathBuf::from("/opt/fc"),
            devices: vec![PathBuf::from("/dev/kvm")],
            ..RulesetInputs::default()
        },
        overhead: MemoryOverhead::default(),
        max_sandbox_connections: 1024,
    }
}

#[test]
fn a_jail_is_planned_from_the_vm_and_the_node() {
    let system = Path::new("/var/lib/agentrun");
    let tree = CgroupTree::new(Path::new("/sys/fs/cgroup"), "n1", system);
    let mut spec = networked_spec("/srv/x").unwrap();
    spec.priority = SandboxClass::BestEffort;
    let description = VmDescription::new(spec).unwrap();
    let jail = Jail::plan(&description, inputs(system, &tree, 6)).unwrap();
    assert_eq!(jail.shape.as_str(), "jailed");
    assert_eq!(
        jail.run_dir.path(),
        system.join("vms/fc-0000000000000009-1")
    );
    assert_eq!(jail.leaf.path(), tree.vms().join("fc-0000000000000009-1"));
    assert_eq!(jail.priority.share, CpuShare::Idle);
    assert_eq!(jail.nofile, 2048);
    assert_eq!(jail.memory_max_bytes, (2048 + 48 + 32 + 8 + 128) << 20);
    assert_eq!(jail.ruleset.abi, 6);
    assert!(
        jail.ruleset
            .rules
            .iter()
            .any(|rule| rule.path == jail.run_dir.path())
    );
    assert_eq!(empty_namespace_name("abc"), "ariso-abc");
}

#[test]
fn a_host_without_landlock_abi_4_runs_no_vmm() {
    let system = Path::new("/var/lib/agentrun");
    let tree = CgroupTree::new(Path::new("/sys/fs/cgroup"), "n1", system);
    let description = VmDescription::new(linux_spec("/srv/x").unwrap()).unwrap();
    assert!(Jail::plan(&description, inputs(system, &tree, 3)).is_err());
}
