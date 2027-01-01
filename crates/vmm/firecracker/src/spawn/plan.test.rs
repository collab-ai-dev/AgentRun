use std::path::Path;

use agentrun_identity::BackendKind;
use agentrun_vmm_driver::jail::cgroup::CgroupTree;
use agentrun_vmm_driver::jail::ruleset::{RulesetInputs, negotiate};

use super::*;

fn inputs<'a>(
    run_dir: &'a RunDir,
    leaf: &'a CgroupLeaf,
    slots: Vec<i32>,
    taps: usize,
    vcpu: bool,
) -> SpawnInputs<'a> {
    let abi = negotiate(6).unwrap();
    SpawnInputs {
        binary: "/opt/firecracker".into(),
        backend_id: run_dir.backend_id(),
        run_dir,
        leaf,
        netns: "/run/netns/ariso-x".into(),
        ruleset: RulesetPlan::new(
            abi,
            &RulesetInputs {
                vmm_binary: "/opt/firecracker".into(),
                run_dir: run_dir.path().to_path_buf(),
                ..RulesetInputs::default()
            },
        ),
        account: AccountConfig {
            base: 1_879_048_192,
            group_gid: 900,
            kvm_gid: 901,
            core_dumps: false,
        },
        max_sandbox_connections: 1024,
        slots,
        tap_queues: taps,
        vcpu_cgroup: vcpu,
        direct_io: true,
        given_back_huge_pages: true,
    }
}

fn fixtures() -> (RunDir, CgroupLeaf) {
    let id = BackendId::new(BackendKind::Firecracker, 0xabc, 7).unwrap();
    let run_dir = RunDir::new(Path::new("/sys-dir"), id);
    let leaf = CgroupTree::new(Path::new("/sys/fs/cgroup"), "n1", Path::new("/sys-dir")).leaf(id);
    (run_dir, leaf)
}

#[test]
fn a_plan_names_every_flag_and_an_empty_environment() {
    let (run_dir, leaf) = fixtures();
    let plan = inputs(&run_dir, &leaf, vec![36, 37], 1, true)
        .plan()
        .unwrap();
    assert_eq!(
        plan.argv,
        [
            "firecracker",
            "--api-sock",
            "vmm/api.sock",
            "--log-path",
            "vmm/vmm.log",
            "--level",
            "Info",
            "--id",
            "fc-0000000000000abc-7",
            "--enable-pci",
            "--create-vm-ahead",
            "--threads-ahead",
            "--direct-io-block-devices",
            "--given-back-huge-pages",
            "--vcpu-cgroup-fd",
            "4",
        ]
    );
    assert!(plan.env.is_empty());
    assert_eq!(plan.cwd, Path::new("/sys-dir/vms/fc-0000000000000abc-7"));
    assert_eq!(plan.cgroup, leaf.path());
    assert_eq!(plan.umask, 0o077);
    assert_eq!(plan.core_limit, Some(1));
    assert_eq!(plan.stdio_from, 35);
    assert_eq!(plan.log, "vmm/vmm.log");
}

#[test]
fn descriptors_go_to_3_on_with_a_bound_past_the_last_slot() {
    let (run_dir, leaf) = fixtures();
    let plan = inputs(&run_dir, &leaf, vec![36, 37, 38], 2, true)
        .plan()
        .unwrap();
    assert_eq!(plan.descriptors.moves, vec![(36, 3), (37, 4), (38, 5)]);
    assert_eq!(plan.given(), vec![3, 4, 5]);
    assert_eq!(plan.descriptors.bound, 39);
    assert_eq!(plan.descriptors.nofile, 2048);
    let vcpu = plan
        .argv
        .iter()
        .position(|arg| arg == "--vcpu-cgroup-fd")
        .unwrap();
    assert_eq!(plan.argv[vcpu + 1], "5");
}

#[test]
fn a_plan_with_no_descriptor_keeps_only_the_block() {
    let (run_dir, leaf) = fixtures();
    let plan = inputs(&run_dir, &leaf, vec![], 0, false).plan().unwrap();
    assert!(plan.descriptors.moves.is_empty());
    assert_eq!(plan.descriptors.bound, 36);
    assert!(!plan.argv.iter().any(|arg| arg == "--vcpu-cgroup-fd"));
}

#[test]
fn slots_that_do_not_match_the_descriptors_are_refused() {
    let (run_dir, leaf) = fixtures();
    assert!(inputs(&run_dir, &leaf, vec![36], 1, true).plan().is_err());
    let too_many: Vec<i32> = (36..36 + 33).collect();
    assert!(inputs(&run_dir, &leaf, too_many, 33, false).plan().is_err());
}

#[test]
fn the_ruleset_grants_the_binary_and_the_run_directory() {
    let (run_dir, leaf) = fixtures();
    let plan = inputs(&run_dir, &leaf, vec![], 0, false).plan().unwrap();
    use agentrun_vmm_driver::jail::ruleset::access;
    assert_ne!(
        plan.ruleset.granted(Path::new("/opt/firecracker")) & access::EXECUTE,
        0
    );
    assert_ne!(
        plan.ruleset.granted(&run_dir.vmm_dir().join("api.sock")) & access::MAKE_SOCK,
        0
    );
    assert_eq!(plan.ruleset.granted(Path::new("/proc/1/mem")), 0);
}
