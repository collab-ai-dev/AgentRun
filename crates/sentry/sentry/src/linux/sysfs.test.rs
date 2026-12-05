use super::*;

#[test]
fn names_of_a_tree_are_plain() {
    assert!(plain_path(b"cpu0/topology/core_id"));
    assert!(plain_path(b"cpuset.cpus.effective"));
    assert!(!plain_path(b"cpu0/../x"));
    assert!(!plain_path(b"/abs"));
    assert!(!plain_path(b"a//b"));
    assert!(!plain_path(b"sp ace"));
}

#[test]
fn the_guests_cpu_tree_lists_and_reads() {
    if let Some(call) = sys::unserved_call() {
        eprintln!(
            "skipped: this host answers ENOSYS to `{call}`, a call of every kernel the sentry runs on; a translator of x86-64 code (Rosetta) answers so"
        );
        return;
    }
    let fd = sys::openat2(
        -100,
        b"/sys/devices/system/cpu",
        (libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC) as u64,
        0,
        0,
    )
    .unwrap();
    #[allow(unsafe_code)]
    // SAFETY: the descriptor was just opened and is the test's alone.
    let owned = unsafe { <OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(fd) };
    let trees = SysTrees {
        cpu: Some(owned),
        ..SysTrees::default()
    };
    let GuestSys::Dir(names) = trees.node(SysTree::Cpu, b"").unwrap() else {
        panic!("the root is no directory");
    };
    assert!(names.iter().any(|(n, dir)| n == b"cpu0" && *dir));
    let GuestSys::File(online) = trees.node(SysTree::Cpu, b"online").unwrap() else {
        panic!("online is no file");
    };
    assert!(online.starts_with(b"0"));
    assert_eq!(trees.node(SysTree::Cpu, b"../x"), Err(Errno::ENOENT));
    assert_eq!(trees.node(SysTree::Node, b""), Err(Errno::ENOENT));
}
