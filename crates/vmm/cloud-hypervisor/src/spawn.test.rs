use std::path::Path;

use agentrun_identity::{BackendId, BackendKind};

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
    assert_eq!(command.cwd, run_dir.path());
    assert_eq!(staged_api_socket(&run_dir), vmm.join("api.sock"));
}

#[test]
fn a_stocked_vmm_gets_every_delta_roots_vms_and_a_known_vm_its_own() {
    let run_dir = run_dir();
    let settings = RulesetSettings {
        landlock_abi: 6,
        vmm_binary: "/opt/ch".into(),
        read_only_dirs: vec!["/srv/kernels".into()],
        delta_roots: vec!["/d1/delta".into(), "/d2/delta".into()],
        display_dir: None,
    };
    let stock = plan_ruleset(&settings, &run_dir, None).unwrap();
    assert!(stock.plan.granted(Path::new("/d1/delta/vms/x/drive-0.cow")) & access::WRITE_FILE != 0);
    assert!(stock.plan.granted(Path::new("/d2/delta/vms/x")) & access::WRITE_FILE != 0);
    assert_eq!(stock.plan.granted(Path::new("/d1/delta/holds/h")), 0);
    assert!(stock.make_dirs.contains(&"/d2/delta/vms".into()));
    let own = plan_ruleset(&settings, &run_dir, Some(Path::new("/d1/delta/vms/ch-1"))).unwrap();
    assert_eq!(own.plan.granted(Path::new("/d2/delta/vms/x")), 0);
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
    let low = RulesetSettings {
        landlock_abi: 3,
        ..settings
    };
    assert!(plan_ruleset(&low, &run_dir, None).is_err());
    assert_eq!(descriptor_plan(1024).unwrap().nofile, 2048);
}
