use std::io::Read;
use std::os::unix::net::UnixStream;
use std::time::Duration;

use super::*;

fn links(entries: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, target) in entries {
        std::os::unix::fs::symlink(target, dir.path().join(name)).unwrap();
    }
    dir
}

#[test]
fn the_one_kvm_vm_descriptor_is_found() {
    let dir = links(&[
        ("0", "/dev/null"),
        ("3", "socket:[1234]"),
        ("7", "anon_inode:kvm-vcpu:0"),
        ("9", "anon_inode:kvm-vm"),
        ("12", "anon_inode:[eventfd]"),
    ]);
    assert_eq!(find_vm_fd(dir.path()).unwrap(), Some(9));
}

#[test]
fn no_vm_or_several_find_none() {
    let none = links(&[("0", "/dev/null"), ("7", "anon_inode:kvm-vcpu:0")]);
    assert_eq!(find_vm_fd(none.path()).unwrap(), None);
    let two = links(&[("4", "anon_inode:kvm-vm"), ("5", "anon_inode:kvm-vm")]);
    assert_eq!(find_vm_fd(two.path()).unwrap(), None);
}

#[test]
fn entries_that_are_not_descriptors_are_skipped() {
    let dir = links(&[("cwd", "anon_inode:kvm-vm"), ("6", "anon_inode:kvm-vm")]);
    assert_eq!(find_vm_fd(dir.path()).unwrap(), Some(6));
}

// Linux only: a pidfd of this process, and its `/proc/<pid>/fd`.
#[cfg(target_os = "linux")]
#[test]
fn a_process_with_no_vm_gives_no_copy() {
    use std::os::fd::AsFd;
    let pidfd = rustix::process::pidfd_open(
        rustix::process::getpid(),
        rustix::process::PidfdFlags::empty(),
    )
    .unwrap();
    assert!(take(std::process::id(), pidfd.as_fd()).unwrap().is_none());
}

#[test]
fn the_closer_closes_what_it_is_handed_on_its_own_threads() {
    let closer = VmCloser::default();
    let mut peers = Vec::new();
    for _ in 0..4 {
        let (held, peer) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        closer.close(OwnedFd::from(held));
        peers.push(peer);
    }
    for mut peer in peers {
        let mut byte = [0_u8; 1];
        assert_eq!(peer.read(&mut byte).unwrap(), 0);
    }
}
