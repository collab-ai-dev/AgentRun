use std::path::PathBuf;

use super::*;
use crate::jail::account::{NO_CORE_LIMIT_BYTES, VMM_UMASK};

fn plan(slots: &[i32]) -> SpawnPlan {
    SpawnPlan {
        binary: PathBuf::from("/usr/bin/vmm"),
        argv: vec!["vmm".into()],
        env: Vec::new(),
        cwd: PathBuf::from("/run/vms/a"),
        cgroup: PathBuf::from("/sys/fs/cgroup/vms/a"),
        netns: PathBuf::from("/run/netns/empty"),
        ruleset: RulesetPlan {
            abi: 6,
            handled_fs: 0,
            handled_net: 0,
            scoped: 0,
            rules: Vec::new(),
            ports: Vec::new(),
        },
        account: AccountConfig {
            base: 100_000,
            group_gid: 10,
            kvm_gid: 11,
            core_dumps: false,
        },
        umask: VMM_UMASK,
        core_limit: Some(NO_CORE_LIMIT_BYTES),
        descriptors: DescriptorPlan::with_nofile(slots, 4_096).unwrap(),
        stdio_from: SHARED_DEVNULL_FD,
        vmm_dir: "vmm".into(),
        log: "vmm/vmm.log".into(),
    }
}

#[test]
fn a_plan_gives_its_slots_from_3_and_one_that_gives_none_keeps_only_the_block() {
    let giving = plan(&[36, 37]);
    assert_eq!(giving.given(), [3, 4]);
    assert_eq!(giving.descriptors.bound, 38);
    let none = plan(&[]);
    assert!(none.given().is_empty());
    // The bound covers the shared `/dev/null`, every standard descriptor's source.
    assert_eq!(none.descriptors.bound, SHARED_DEVNULL_FD + 1);
    assert!(none.stdio_from < none.descriptors.bound);
}

#[test]
fn a_limit_below_the_block_is_refused() {
    assert!(DescriptorPlan::with_nofile(&[], 36).is_ok());
    assert!(DescriptorPlan::with_nofile(&[], 35).is_err());
    assert!(DescriptorPlan::with_nofile(&[36, 37], 37).is_err());
}

#[cfg(not(target_os = "linux"))]
#[test]
fn off_linux_no_vmm_is_spawned() {
    let error = execute(&plan(&[])).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
}
