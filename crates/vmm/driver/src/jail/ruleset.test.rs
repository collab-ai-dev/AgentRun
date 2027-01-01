use std::path::Path;

use super::*;

fn inputs() -> RulesetInputs {
    RulesetInputs {
        vmm_binary: "/opt/agentrun/firecracker".into(),
        read_only_dirs: vec!["/var/lib/agentrun/kernels".into(), "/data0/tools".into()],
        devices: vec!["/dev/kvm".into()],
        run_dir: "/var/lib/agentrun/vms/fc-0000000000000001-1".into(),
        delta_dir: Some("/data0/deltas/vms/fc-0000000000000001-1".into()),
        other_delta_dirs: Vec::new(),
        capture_dirs: vec!["/data0/deltas/vms/fc-0000000000000001-1/capture".into()],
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
    // The run directory makes files only in `vmm/`: a capture's are made in the delta directory.
    assert_eq!(plan.granted(&run.join("capture/x")) & access::MAKE_REG, 0);
    assert_eq!(
        plan.granted(Path::new("/var/lib/agentrun/vms/fc-0000000000000002-1")),
        0
    );
    // The VM's delta directory: its own files, made only in `capture/`, and no socket there.
    let delta = Path::new("/data0/deltas/vms/fc-0000000000000001-1");
    let own = plan.granted(&delta.join("drive-0.cow"));
    assert_ne!(own & access::WRITE_FILE, 0);
    assert_eq!(own & (access::MAKE_REG | access::MAKE_SOCK), 0);
    let capture = plan.granted(&delta.join("capture/state.json"));
    assert_ne!(capture & access::MAKE_REG, 0);
    assert_ne!(capture & access::WRITE_FILE, 0);
    assert_eq!(capture & access::MAKE_SOCK, 0);
    // Nothing lets a VMM remove, rename, link, list beyond its grants or make a directory.
    for path in [
        run.to_path_buf(),
        run.join("vmm"),
        delta.to_path_buf(),
        delta.join("capture"),
    ] {
        let granted = plan.granted(&path);
        for right in [
            access::REMOVE_FILE,
            access::REMOVE_DIR,
            access::MAKE_DIR,
            access::MAKE_SYM,
            access::MAKE_FIFO,
            access::REFER,
        ] {
            assert_eq!(granted & right, 0, "{} {right:#x}", path.display());
        }
    }
    // No other VM's delta directory.
    assert_eq!(
        plan.granted(Path::new(
            "/data0/deltas/vms/fc-0000000000000002-1/capture/x"
        )),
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
    assert_eq!(plan.handled_net, net::BIND_TCP | net::CONNECT_TCP);
    assert_eq!(plan.ports, [], "no port is granted");
    assert_eq!(plan.scoped, 0);
    for rule in &plan.rules {
        assert_eq!(rule.access & access::IOCTL_DEV, 0);
    }
}

#[test]
fn the_device_nodes_of_the_run_and_delta_directories_take_their_ioctls_and_none_is_made() {
    // The node makes a node of each block device the VMM opens where the VMM's ruleset reaches
    // it: a Firecracker restore's memory device in the run directory, each served device's alias
    // and a Cloud Hypervisor restore's memory device in the delta directory. The VMM asks a
    // node's size there (`BLKGETSIZE64`) but makes none itself.
    let plan = RulesetPlan::new(6, &inputs());
    let run = Path::new("/var/lib/agentrun/vms/fc-0000000000000001-1");
    let delta = Path::new("/data0/deltas/vms/fc-0000000000000001-1");
    for node in [
        run.join("restore.memory-device"),
        delta.join("drive-2.device"),
        delta.join("restore/memory-ranges"),
    ] {
        let granted = plan.granted(&node);
        assert_ne!(granted & access::IOCTL_DEV, 0, "{}", node.display());
        assert_ne!(granted & access::READ_FILE, 0, "{}", node.display());
    }
    for dir in [
        run.to_path_buf(),
        run.join("vmm"),
        run.join("capture"),
        delta.to_path_buf(),
        delta.join("capture"),
    ] {
        assert_eq!(
            plan.granted(&dir) & (access::MAKE_BLOCK | access::MAKE_CHAR),
            0,
            "{}",
            dir.display()
        );
    }
    // Another VM's delta directory takes no ioctl.
    let other = Path::new("/data0/deltas/vms/fc-0000000000000002-1/drive-2.device");
    assert_eq!(plan.granted(other) & access::IOCTL_DEV, 0);
}

#[test]
fn a_vmm_known_before_its_vm_reaches_its_own_directory_of_each_root_and_no_other() {
    let own = |root: &str| PathBuf::from(format!("/{root}/deltas/vms/ch-0000000000000001-1"));
    let plan = RulesetPlan::new(
        6,
        &RulesetInputs {
            delta_dir: Some(own("data0")),
            other_delta_dirs: vec![own("data1")],
            capture_dirs: vec![own("data0").join("capture"), own("data1").join("capture")],
            ..inputs()
        },
    );
    for root in ["data0", "data1"] {
        let dir = own(root);
        assert_ne!(
            plan.granted(&dir.join("drive-1.cow")) & access::WRITE_FILE,
            0
        );
        assert_eq!(plan.granted(&dir.join("drive-1.cow")) & access::MAKE_REG, 0);
        assert_ne!(
            plan.granted(&dir.join("capture/state.json")) & access::MAKE_REG,
            0
        );
    }
    // Another VM's directory, and the root's own directories, are out of reach.
    for other in [
        "/data0/deltas/vms/ch-0000000000000002-1/drive-1.cow",
        "/data1/deltas/vms/sandbox.g1/drive-1.cow",
        "/data0/deltas/holds/snap/snap.d1.cow",
    ] {
        assert_eq!(plan.granted(Path::new(other)), 0, "{other}");
    }
}
