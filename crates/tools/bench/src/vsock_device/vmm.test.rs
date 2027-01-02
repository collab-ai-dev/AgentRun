use super::*;

fn args(vmm: Kind) -> Args {
    Args {
        vmm,
        binary: "/opt/vmm".into(),
        kernel: "/opt/vmlinux".into(),
        guest_program: "/opt/guest".into(),
        work_dir: "/tmp".into(),
        vcpus: 2,
        memory_mib: 512,
    }
}

#[test]
fn both_vmms_boot_the_same_guest() {
    let config = firecracker_config(&args(Kind::Firecracker));
    let flags = cloud_hypervisor_flags(&args(Kind::CloudHypervisor));
    let flag = |name: &str| {
        let at = flags.iter().position(|flag| flag == name).unwrap();
        flags[at + 1].as_str()
    };
    assert_eq!(config["boot-source"]["boot_args"], flag("--cmdline"));
    assert!(flag("--cmdline").ends_with(" -- vsock-serve --port 5000"));
    assert_eq!(config["boot-source"]["kernel_image_path"], flag("--kernel"));
    assert_eq!(config["boot-source"]["initrd_path"], flag("--initramfs"));
    assert_eq!(config["machine-config"]["mem_size_mib"], 512);
    assert_eq!(flag("--memory"), "size=512M");
    assert_eq!(flag("--cpus"), "boot=2");
    assert_eq!(config["vsock"]["uds_path"], SOCKET);
    assert_eq!(flag("--vsock"), "cid=3,socket=vsock.sock");
}

#[test]
fn a_process_is_stopped_by_its_state_and_not_by_its_name() {
    assert_eq!(state("7 (fire) T) S 1 7 7 0"), Some('S'));
    assert_eq!(state("7 (firecracker) T 1 7 7 0"), Some('T'));
    assert_eq!(state(""), None);
}
