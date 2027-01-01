use super::*;

#[test]
fn a_spawn_gives_no_descriptor_and_runs_jailed_in_its_leaf() {
    use agentrun_identity::{BackendId, BackendKind};
    use agentrun_vmm_driver::jail::account::AccountConfig;
    use agentrun_vmm_driver::jail::cgroup::CgroupTree;
    use agentrun_vmm_driver::jail::ruleset::RulesetPlan;
    use agentrun_vmm_driver::jail::run_dir::RunDir;

    use crate::spawn::VmmCommand;

    let id = BackendId::new(BackendKind::CloudHypervisor, 0xab, 3).unwrap();
    let run_dir = RunDir::new(Path::new("/srv/sys"), id);
    let leaf = CgroupTree::new(Path::new("/sys/fs/cgroup"), "node", Path::new("/srv/sys")).leaf(id);
    let command = VmmCommand::new(Path::new("/opt/ch"), &run_dir);
    let ruleset = RulesetPlan {
        abi: 6,
        handled_fs: 0,
        handled_net: 0,
        scoped: 0,
        rules: Vec::new(),
        ports: Vec::new(),
    };
    let account = AccountConfig {
        base: 100_000,
        group_gid: 10,
        kvm_gid: 11,
        core_dumps: false,
    };
    let request = SpawnRequest {
        backend_id: id,
        run_dir: &run_dir,
        leaf: &leaf,
        resizable: false,
        ready: false,
        command: &command,
        ruleset: &ruleset,
        make_dirs: &[],
        account,
        nofile: 2_048,
    };
    let plan = plan_spawn(Path::new("/run/netns/empty"), &request).unwrap();
    assert_eq!(plan.binary, Path::new("/opt/ch"));
    assert_eq!(plan.argv[0], PROGRAM);
    assert_eq!(plan.argv.len(), command.args.len() + 1);
    assert!(plan.env.is_empty());
    assert_eq!(plan.cwd, run_dir.path());
    assert_eq!(plan.cgroup, leaf.path());
    assert_eq!(plan.netns, Path::new("/run/netns/empty"));
    assert!(plan.given().is_empty());
    assert_eq!(plan.descriptors.nofile, 2_048);
    assert_eq!(plan.descriptors.bound, SHARED_DEVNULL_FD + 1);
    assert_eq!(plan.stdio_from, SHARED_DEVNULL_FD);
    assert_eq!(plan.umask, VMM_UMASK);
    assert_eq!(plan.core_limit, Some(NO_CORE_LIMIT_BYTES));
    assert_eq!(
        run_dir.path().join(&plan.log),
        run_dir.vmm_dir().join(VMM_LOG_FILE)
    );
    assert_eq!(run_dir.path().join(&plan.vmm_dir), run_dir.vmm_dir());
    // A limit that would not cover the block is refused before any process exists.
    let tight = SpawnRequest {
        nofile: 8,
        ..request
    };
    assert!(plan_spawn(Path::new("/run/netns/empty"), &tight).is_err());
}
