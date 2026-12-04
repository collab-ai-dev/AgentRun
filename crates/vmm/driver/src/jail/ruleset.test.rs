use std::path::Path;

use super::*;

fn inputs() -> RulesetInputs {
    RulesetInputs {
        vmm_binary: "/opt/agentrun/firecracker".into(),
        read_only_dirs: vec!["/var/lib/agentrun/kernels".into(), "/data0/tools".into()],
        devices: vec!["/dev/kvm".into()],
        run_dir: "/var/lib/agentrun/vms/fc-0000000000000001-1".into(),
        delta_dir: Some("/data0/deltas/vms/fc-0000000000000001-1".into()),
        display_dir: None,
    }
}

#[test]
fn an_abi_below_4_is_refused_and_one_above_6_capped() {
    let error = negotiate(3).unwrap_err();
    assert!(error.to_string().contains("host.landlock"), "{error}");
    assert_eq!(negotiate(4).unwrap(), 4);
    assert_eq!(negotiate(6).unwrap(), 6);
    assert_eq!(negotiate(9).unwrap(), 6);
}

#[test]
fn each_abi_handles_what_it_knows() {
    assert_eq!(handled_fs(1), (1 << 13) - 1);
    assert_eq!(handled_fs(4) & access::IOCTL_DEV, 0);
    assert_ne!(handled_fs(4) & access::TRUNCATE, 0);
    assert_ne!(handled_fs(5) & access::IOCTL_DEV, 0);
    assert_eq!(scoped(5), 0);
    assert_eq!(scoped(6), scope::ABSTRACT_UNIX_SOCKET | scope::SIGNAL);
}

#[test]
fn the_plan_grants_each_path_its_rights_and_nothing_else() {
    let plan = RulesetPlan::new(6, &inputs());
    assert_eq!(plan.abi, 6);
    assert_eq!(plan.handled_fs, handled_fs(6));
    let binary = plan.granted(Path::new("/opt/agentrun/firecracker"));
    assert_eq!(binary, access::EXECUTE | access::READ_FILE);
    let kernel = plan.granted(Path::new("/var/lib/agentrun/kernels/vmlinux"));
    assert_eq!(kernel, access::READ_FILE | access::READ_DIR);
    let kvm = plan.granted(Path::new("/dev/kvm"));
    assert_ne!(kvm & access::IOCTL_DEV, 0);
    assert_ne!(kvm & access::WRITE_FILE, 0);
    assert_eq!(plan.granted(Path::new("/dev/urandom")), 0);
    assert_eq!(plan.granted(Path::new("/proc/self/pagemap")), 0);
    let run = Path::new("/var/lib/agentrun/vms/fc-0000000000000001-1");
    assert_eq!(plan.granted(&run.join("owner.json")) & access::MAKE_REG, 0);
    assert_ne!(
        plan.granted(&run.join("vmm/api.sock")) & access::MAKE_SOCK,
        0
    );
    assert_ne!(plan.granted(&run.join("capture/x")) & access::MAKE_REG, 0);
    assert_eq!(
        plan.granted(Path::new("/var/lib/agentrun/vms/fc-0000000000000002-1")),
        0
    );
    // A file's rule holds only file rights.
    for rule in plan.rules.iter().filter(|rule| !rule.directory) {
        assert_eq!(rule.access & !access::FILE, 0, "{rule:?}");
    }
}

#[test]
fn an_older_abi_drops_the_rights_it_does_not_know() {
    let plan = RulesetPlan::new(4, &inputs());
    assert_eq!(plan.scoped, 0);
    for rule in &plan.rules {
        assert_eq!(rule.access & access::IOCTL_DEV, 0);
    }
}

#[test]
fn the_device_nodes_of_the_run_directory_take_their_ioctls_and_none_is_made() {
    // The node makes a node of each block device the VMM opens (a memory device among them) in
    // the run directory; the VMM asks its size there (`BLKGETSIZE64`) but makes none itself.
    let plan = RulesetPlan::new(6, &inputs());
    let node = Path::new("/var/lib/agentrun/vms/fc-0000000000000001-1/restore.memory-device");
    let granted = plan.granted(node);
    assert_ne!(granted & access::IOCTL_DEV, 0);
    assert_ne!(granted & access::READ_FILE, 0);
    for made in ["", "vmm", "capture"] {
        let dir = Path::new("/var/lib/agentrun/vms/fc-0000000000000001-1").join(made);
        assert_eq!(
            plan.granted(&dir) & (access::MAKE_BLOCK | access::MAKE_CHAR),
            0
        );
    }
    // The delta directory holds no device: it takes no ioctl.
    let delta = Path::new("/data0/deltas/vms/fc-0000000000000001-1/x");
    assert_eq!(plan.granted(delta) & access::IOCTL_DEV, 0);
}
