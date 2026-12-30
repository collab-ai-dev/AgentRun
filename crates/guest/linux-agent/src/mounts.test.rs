use super::*;

fn parse(cmdline: &str) -> BootArguments {
    BootArguments::parse(cmdline).unwrap()
}

fn rooted(root: &str) -> BootArguments {
    BootArguments {
        root: root.to_string(),
        ..BootArguments::default()
    }
}

const OVERLAY: &str = "\
22 1 254:0 / / ro,relatime - erofs /dev/vda ro,user_xattr
30 22 0:25 / / rw,noatime - overlay overlay rw,lowerdir=/mnt/lower,upperdir=/mnt/disk/upper,workdir=/mnt/disk/work,volatile
31 30 254:16 / /run/agentrun-storage/root rw,noatime - ext4 /dev/vdb rw
32 30 254:32 / /run/agentrun-storage/lower ro,relatime - erofs /dev/vdc ro,dax=always,user_xattr
33 30 0:5 / /dev rw,nosuid - devtmpfs devtmpfs rw,size=4k
34 30 0:26 / /mnt/with\\040space rw - tmpfs tmp\\040fs rw
";

#[test]
fn mountinfo_lines_are_read_with_their_escapes() {
    let mounts = parse_mountinfo(OVERLAY);
    assert_eq!(mounts.len(), 6);
    assert_eq!(mounts[1].filesystem, "overlay");
    assert_eq!(mounts[5].point, "/mnt/with space");
    assert_eq!(mounts[5].source, "tmp fs");
    assert!(parse_mountinfo("garbage\n").is_empty());
}

#[test]
fn an_overlay_root_names_its_disk_and_its_lower_with_the_layers_the_kernel_holds() {
    let boot = parse(
        "agentrun_root=block:/dev/vdb agentrun_lower=/dev/vdc agentrun_lower_devices=/dev/vdd,/dev/vde",
    );
    let state = rootfs(&parse_mountinfo(OVERLAY), &boot, |device| {
        device == "/dev/vdd"
    });
    assert_eq!(state.transport, RootfsTransport::Block);
    assert_eq!(state.device, "vdb");
    assert_eq!(state.source, "overlay");
    assert_eq!(state.filesystem, "overlay");
    assert!(!state.read_only);
    assert!(!state.dax);
    let lower = state.lower.unwrap();
    assert_eq!(lower.device, "vdc");
    assert_eq!(lower.devices, vec!["vdd"]);
    assert_eq!(lower.filesystem, "erofs");
    assert!(lower.read_only);
    assert!(lower.dax);
}

#[test]
fn a_plain_root_names_its_device() {
    let text = "22 1 254:0 / / rw,relatime - ext4 /dev/vda rw\n";
    let boot = parse("agentrun_root=whole_disk:/dev/vda agentrun_lower=/dev/vdb");
    let state = rootfs(&parse_mountinfo(text), &boot, |_| false);
    assert_eq!(state.transport, RootfsTransport::WholeDisk);
    assert_eq!(state.device, "vda");
    assert_eq!(state.filesystem, "ext4");
    assert_eq!(state.lower, None);
    let unnamed = rootfs(&parse_mountinfo(text), &rooted(""), |_| false);
    assert_eq!(unnamed.transport, RootfsTransport::Unknown);
    assert_eq!(unnamed.device, "vda");
    // A root with no transport word keeps its device.
    let bare = rootfs(&parse_mountinfo(text), &rooted("/dev/vdz"), |_| false);
    assert_eq!(bare.transport, RootfsTransport::Block);
    assert_eq!(bare.device, "vdz");
    let none = rootfs(&[], &rooted(""), |_| false);
    assert_eq!(none.transport, RootfsTransport::Unknown);
    assert!(none.device.is_empty());
}

#[cfg(not(target_os = "linux"))]
#[test]
fn no_device_is_held_off_linux() {
    assert!(!held_by_kernel("/dev/null"));
}

#[test]
fn the_root_s_own_device_is_the_one_its_boot_argument_names() {
    let of = |root: &str| root_device(&rooted(root));
    assert_eq!(of("block:/dev/vda"), Some("/dev/vda".to_owned()));
    assert_eq!(of("whole_disk:vdb"), Some("/dev/vdb".to_owned()));
    assert_eq!(of("/dev/vdc"), Some("/dev/vdc".to_owned()));
    // A root that is no disk of this guest: pmem, or an argument that names none.
    assert_eq!(of("pmem:/dev/pmem0"), None);
    assert_eq!(of("vda"), None);
    assert_eq!(of(""), None);
}
