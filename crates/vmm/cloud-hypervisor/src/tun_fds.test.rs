#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::symlink;

use super::{attached_tap, find_tun_fds};

#[test]
fn the_tun_descriptors_are_the_ones_linked_to_the_tun_device_lowest_first() {
    let dir = tempfile::tempdir().unwrap();
    for (name, target) in [
        ("7", "/dev/net/tun"),
        ("3", "/dev/net/tun"),
        ("4", "/dev/null"),
        ("5", "socket:[123]"),
        ("cwd", "/dev/net/tun"),
    ] {
        symlink(target, dir.path().join(name)).unwrap();
    }
    assert_eq!(find_tun_fds(dir.path()).unwrap(), [3, 7]);
    assert!(find_tun_fds(&dir.path().join("gone")).is_err());
}

#[test]
fn a_tun_descriptors_tap_is_the_one_its_fdinfo_names() {
    let attached = "pos:\t0\nflags:\t02004002\nmnt_id:\t25\nino:\t1045\niff:\tar-3f2a\n";
    assert_eq!(attached_tap(attached), Some("ar-3f2a"));
    assert_eq!(attached_tap("pos:\t0\nflags:\t02\n"), None);
    assert_eq!(attached_tap("pos:\t0\niff:\t\n"), None);
}

// A pidfd and /proc are Linux's.
#[cfg(target_os = "linux")]
#[test]
fn a_process_with_no_attached_queue_gives_none_for_a_tap() {
    use std::os::fd::AsFd;
    let pid = std::process::id();
    let pidfd = rustix::process::pidfd_open(
        rustix::process::Pid::from_raw(i32::try_from(pid).unwrap()).unwrap(),
        rustix::process::PidfdFlags::empty(),
    )
    .unwrap();
    // A TUN descriptor attached to no TAP, where this host lets the test open one.
    let unattached = std::fs::File::options()
        .read(true)
        .write(true)
        .open("/dev/net/tun")
        .ok();
    let copies = super::take(pid, pidfd.as_fd()).unwrap();
    assert!(copies.len() >= usize::from(unattached.is_some()));
    assert!(
        super::take_attached(pid, pidfd.as_fd(), "ar-none")
            .unwrap()
            .is_none()
    );
}
