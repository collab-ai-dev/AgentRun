use std::path::{Path, PathBuf};

use agentrun_identity::{BackendId, BackendKind};
use agentrun_vmm_driver::jail::ruleset::access;

use super::*;

fn run_dir() -> RunDir {
    RunDir::new(
        Path::new("/srv/sys"),
        BackendId::new(BackendKind::CloudHypervisor, 0xab, 3).unwrap(),
    )
}

#[test]
fn the_command_makes_its_socket_and_log_in_vmm() {
    let run_dir = run_dir();
    let command = VmmCommand::new(Path::new("/opt/ch"), &run_dir);
    let args: Vec<String> = command
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let vmm = run_dir.vmm_dir();
    assert_eq!(
        args,
        vec![
            "--api-socket".to_string(),
            format!("path={}", vmm.join("api.sock").display()),
            "--log-file".to_string(),
            vmm.join("vmm.log").display().to_string(),
            "--guest-reset-action".to_string(),
            "exit-vmm".to_string(),
        ]
    );
    let same = command.clone().given_back_huge_pages(false);
    assert_eq!(same.args, command.args);
    let left = command.clone().given_back_huge_pages(true);
    assert_eq!(left.args.last().unwrap(), "--given-back-huge-pages");
    assert_eq!(command.cwd, run_dir.path());
    assert_eq!(staged_api_socket(&run_dir), vmm.join("api.sock"));
}

#[test]
fn a_vmm_reaches_its_own_display_and_no_other_s() {
    let run_dir = run_dir();
    let settings = RulesetSettings {
        landlock_abi: 6,
        vmm_binary: "/opt/ch".into(),
        display_dir: Some("/run/agentrun/display".into()),
        ..RulesetSettings::default()
    };
    let planned = plan_ruleset(&settings, &run_dir, &[], None).unwrap();
    let granted = |dir: String| {
        let file = Path::new("/run/agentrun/display")
            .join(dir)
            .join("framebuffer");
        planned.plan.granted(&file)
    };
    let own = granted(run_dir.backend_id().to_string());
    let used = access::READ_FILE | access::WRITE_FILE;
    assert_eq!(own & used, used);
    assert_eq!(own & access::MAKE_REG, 0);
    let other = BackendId::new(BackendKind::CloudHypervisor, 0xdead, 9).unwrap();
    assert_eq!(granted(other.to_string()), 0);
    assert_eq!(granted(".".to_owned()), 0);
    // A node with no desktop guest grants none.
    let none = RulesetSettings {
        display_dir: None,
        ..settings
    };
    let planned = plan_ruleset(&none, &run_dir, &[], None).unwrap();
    let file = Path::new("/run/agentrun/display").join(run_dir.backend_id().to_string());
    assert_eq!(planned.plan.granted(&file), 0);
}

#[test]
fn a_vmm_spawned_before_its_vm_gets_its_own_directory_of_each_root_and_nothing_else() {
    let run_dir = run_dir();
    let settings = RulesetSettings {
        landlock_abi: 6,
        vmm_binary: "/opt/ch".into(),
        read_only_dirs: vec!["/srv/kernels".into()],
        delta_roots: vec!["/d1/delta".into(), "/d2/delta".into()],
        display_dir: None,
    };
    let id = BackendId::new(BackendKind::CloudHypervisor, 0xab, 3).unwrap();
    // A VMM spawned before its VM is known: `vms/<backend id>` of every delta root, the first
    // root's first.
    let own = delta_dirs(&settings, id, None);
    assert_eq!(
        own,
        vec![
            PathBuf::from("/d1/delta/vms").join(id.to_string()),
            PathBuf::from("/d2/delta/vms").join(id.to_string()),
        ]
    );
    assert_eq!(own[1], own_delta_dir(Path::new("/d2/delta"), id));
    let stock = plan_ruleset(&settings, &run_dir, &own, None).unwrap();
    for dir in &own {
        let granted = stock.plan.granted(&dir.join("drive-0.cow"));
        assert_ne!(granted & access::WRITE_FILE, 0, "{}", dir.display());
        assert_ne!(granted & access::IOCTL_DEV, 0, "{}", dir.display());
        assert_eq!(granted & access::MAKE_REG, 0, "{}", dir.display());
        assert_ne!(
            stock.plan.granted(&dir.join("capture/state.json")) & access::MAKE_REG,
            0,
            "{}",
            dir.display()
        );
    }
    // Nothing else of a delta root: neither `vms/` itself, another VM's directory, nor `holds/`.
    for other in [
        "/d1/delta/vms",
        "/d1/delta/vms/ch-00000000000000ab-4/drive-0.cow",
        "/d2/delta/vms/sandbox.g1/drive-0.cow",
        "/d1/delta/holds/h",
    ] {
        assert_eq!(stock.plan.granted(Path::new(other)), 0, "{other}");
    }
    // The own directories are made before the spawn, with their `capture/`: the host makes only
    // the run directory's `vmm/`.
    assert_eq!(stock.make_dirs, vec![run_dir.vmm_dir()]);
    // A VMM spawned for its VM gets that VM's chain directory alone.
    let chain = Path::new("/d1/delta/vms/ch-1");
    let known = delta_dirs(&settings, id, Some(chain));
    assert_eq!(known, vec![chain.to_path_buf()]);
    let own = plan_ruleset(&settings, &run_dir, &known, None).unwrap();
    assert_eq!(own.plan.granted(Path::new("/d2/delta/vms/x")), 0);
    assert_eq!(
        own.plan
            .granted(&PathBuf::from("/d2/delta/vms").join(id.to_string())),
        0
    );
    // The VMM makes a capture's files in its delta directory's `capture/` alone, and its
    // sockets and log in its run directory's `vmm/`, the one directory the spawn makes.
    let made = |path: &str| own.plan.granted(Path::new(path)) & access::MAKE_REG != 0;
    assert!(made("/d1/delta/vms/ch-1/capture/state.json"));
    assert!(!made("/d1/delta/vms/ch-1/state.json"));
    assert_eq!(
        own.plan.granted(&run_dir.path().join("capture/state.json")) & access::MAKE_REG,
        0
    );
    assert_eq!(own.make_dirs, vec![run_dir.vmm_dir()]);
    assert!(
        own.plan
            .granted(Path::new("/d1/delta/vms/ch-1/drive-2.device"))
            & access::IOCTL_DEV
            != 0
    );
    assert!(own.plan.granted(Path::new("/dev/urandom")) & access::READ_FILE != 0);
    assert!(own.plan.granted(Path::new("/opt/ch")) & access::EXECUTE != 0);
    // The CPU profiles, where the node applies them, are read and nothing more; with no profile
    // directory, none is granted.
    let profile = Path::new("/srv/profiles/p.json");
    assert_eq!(own.plan.granted(profile), 0);
    let profiled = plan_ruleset(
        &settings,
        &run_dir,
        &known,
        Some(Path::new("/srv/profiles")),
    )
    .unwrap();
    assert_eq!(
        profiled.plan.granted(profile),
        access::READ_FILE | access::READ_DIR
    );
    // A node with no delta root: no delta directory at all.
    let rootless = RulesetSettings {
        delta_roots: Vec::new(),
        ..settings.clone()
    };
    assert!(delta_dirs(&rootless, id, None).is_empty());
    let low = RulesetSettings {
        landlock_abi: 3,
        ..settings
    };
    assert!(plan_ruleset(&low, &run_dir, &[], None).is_err());
    assert_eq!(descriptor_plan(1024).unwrap().nofile, 2048);
}
