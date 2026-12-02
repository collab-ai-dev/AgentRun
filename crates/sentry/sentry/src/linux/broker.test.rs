//! A helper's network namespace: `lo` comes up at index 1 and is the namespace's only device.
//! Making a network namespace needs `CAP_SYS_ADMIN` and bringing `lo` up `CAP_NET_ADMIN`: the
//! test runs as root and says so where it cannot. The broker and its helpers whole run under
//! their filters, which allow x86_64 calls alone.

use super::*;

const SIOCGIFINDEX: u64 = 0x8933;
const SIOCGIFCONF: u64 = 0x8912;

/// The child: 0 on success, else the step that failed.
#[allow(unsafe_code)]
fn lo_child() -> i32 {
    if plain(libc::SYS_unshare, args(&[libc::CLONE_NEWNET as u64])).is_err() {
        return 10;
    }
    let Ok(s) = plain(
        libc::SYS_socket,
        args(&[
            libc::AF_INET as u64,
            (libc::SOCK_DGRAM | libc::SOCK_CLOEXEC) as u64,
            0,
        ]),
    ) else {
        return 11;
    };
    let s = s as i32;
    // Down before.
    let mut req = [0u8; 40];
    req[..2].copy_from_slice(b"lo");
    // SAFETY: the request is a 40-byte `ifreq` on this stack, borrowed mutably for the call.
    if unsafe {
        call(
            libc::SYS_ioctl,
            args(&[s as u64, SIOCGIFFLAGS, req.as_mut_ptr() as u64]),
        )
    }
    .is_err()
        || u16::from_ne_bytes([req[16], req[17]]) & IFF_UP != 0
    {
        return 12;
    }
    if lo_up().is_err() {
        return 13;
    }
    let mut req = [0u8; 40];
    req[..2].copy_from_slice(b"lo");
    // SAFETY: as above.
    if unsafe {
        call(
            libc::SYS_ioctl,
            args(&[s as u64, SIOCGIFFLAGS, req.as_mut_ptr() as u64]),
        )
    }
    .is_err()
        || u16::from_ne_bytes([req[16], req[17]]) & IFF_UP == 0
    {
        return 14;
    }
    let mut req = [0u8; 40];
    req[..2].copy_from_slice(b"lo");
    // SAFETY: as above.
    if unsafe {
        call(
            libc::SYS_ioctl,
            args(&[s as u64, SIOCGIFINDEX, req.as_mut_ptr() as u64]),
        )
    }
    .is_err()
        || i32::from_ne_bytes([req[16], req[17], req[18], req[19]]) != 1
    {
        return 15;
    }
    // The only device with an address: `lo`.
    let mut buf = [0u8; 40 * 8];
    let mut conf = [buf.len() as u64, buf.as_mut_ptr() as u64];
    // SAFETY: the record is 16 bytes on this stack and names the buffer, both borrowed mutably.
    if unsafe {
        call(
            libc::SYS_ioctl,
            args(&[s as u64, SIOCGIFCONF, conf.as_mut_ptr() as u64]),
        )
    }
    .is_err()
        || conf[0] as u32 != 40
        || &buf[..3] != b"lo\0"
    {
        return 16;
    }
    0
}

#[test]
#[allow(unsafe_code)]
fn a_new_network_namespace_brings_its_loopback_up() {
    if plain(libc::SYS_geteuid, [0; 6]).unwrap_or(1) != 0 {
        eprintln!("skipped: making a network namespace needs root");
        return;
    }
    // SAFETY: the child calls only raw system calls and `_exit`.
    let pid = unsafe { libc::fork() };
    assert!(pid >= 0);
    if pid == 0 {
        super::super::waiter::exit(lo_child());
    }
    let mut status = 0i32;
    // SAFETY: the status is one `int` on this stack, borrowed for the call.
    assert_eq!(unsafe { libc::waitpid(pid, &mut status, 0) }, pid);
    assert!(
        libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0,
        "child status {status:#x}"
    );
}

#[test]
fn a_helper_makes_only_its_kinds() {
    use crate::maker::helper_makes;
    assert!(helper_makes(libc::AF_INET6, libc::SOCK_STREAM, 0));
    assert!(helper_makes(libc::AF_NETLINK, libc::SOCK_RAW, 0));
    assert!(!helper_makes(libc::AF_UNIX, libc::SOCK_STREAM, 0));
    assert!(!helper_makes(libc::AF_INET, libc::SOCK_RAW, 1));
}
