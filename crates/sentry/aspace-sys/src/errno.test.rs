use super::*;

#[test]
fn values_are_the_guest_kernels() {
    assert_eq!(Errno::EPERM.0, 1);
    assert_eq!(Errno::EAGAIN.0, 11);
    assert_eq!(Errno::EINVAL.0, 22);
    assert_eq!(Errno::ENOSYS.0, 38);
    assert_eq!(Errno::ELOOP.0, 40);
    assert_eq!(Errno::EMSGSIZE.0, 90);
    assert_eq!(Errno::EOPNOTSUPP.0, 95);
    assert_eq!(Errno::ETIMEDOUT.0, 110);
    assert_eq!(Errno::EHWPOISON.0, 133);
    assert_eq!(Errno::EWOULDBLOCK, Errno::EAGAIN);
    assert_eq!(Errno::ENOTSUP, Errno::EOPNOTSUPP);
}

#[test]
fn names_and_forms() {
    assert_eq!(Errno::ENOENT.name(), Some("ENOENT"));
    assert_eq!(Errno(41).name(), None);
    assert_eq!(format!("{:?}", Errno::EBADF), "EBADF");
    assert_eq!(format!("{:?}", Errno(1000)), "Errno(1000)");
    assert_eq!(Errno::EINTR.to_string(), "EINTR (4)");
    assert_eq!(Errno::ENOSYS.to_rax(), (-38i64) as u64);
    assert_eq!(Errno::from_ret(-2), Some(Errno::ENOENT));
    assert_eq!(Errno::from_ret(0), None);
    assert_eq!(Errno::from_ret(-4096), None);
}

#[test]
fn restart_codes() {
    for e in [
        Errno::ERESTARTSYS,
        Errno::ERESTARTNOINTR,
        Errno::ERESTARTNOHAND,
        Errno::ENOIOCTLCMD,
        Errno::ERESTART_RESTARTBLOCK,
    ] {
        assert!(e.is_restart(), "{e:?}");
    }
    assert!(!Errno::EINTR.is_restart());
    assert!(!Errno(517).is_restart());
}
