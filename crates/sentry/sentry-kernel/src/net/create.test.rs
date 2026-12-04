use super::*;

fn any_group() -> bool {
    true
}

fn no_group() -> bool {
    false
}

#[test]
fn socket_checks_flags_family_and_type_in_order() {
    assert_eq!(
        check_socket(AF_MAX, 0x100, 0, any_group),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        check_socket(AF_MAX, SOCK_STREAM, 0, any_group),
        Err(Errno::EAFNOSUPPORT)
    );
    assert_eq!(
        check_socket(-1, SOCK_STREAM, 0, any_group),
        Err(Errno::EAFNOSUPPORT)
    );
    assert_eq!(
        check_socket(AF_INET, SOCK_MAX, 0, any_group),
        Err(Errno::EINVAL)
    );
    // Packet, vsock and alg: not served.
    for f in [17, 40, 38] {
        assert_eq!(
            check_socket(f, SOCK_DGRAM, 0, any_group),
            Err(Errno::EAFNOSUPPORT)
        );
    }
}

#[test]
fn the_inet_row() {
    let ok = |ty, p| check_socket(AF_INET, ty, p, any_group).map(|k| (k.ty, k.protocol));
    assert_eq!(ok(SOCK_STREAM, 0), Ok((SOCK_STREAM, 0)));
    assert_eq!(
        ok(SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 6),
        Ok((SOCK_STREAM, 6))
    );
    assert_eq!(ok(SOCK_DGRAM, 17), Ok((SOCK_DGRAM, 17)));
    // The protocol bound is checked first.
    assert_eq!(ok(SOCK_RAW, IPPROTO_MAX), Err(Errno::EINVAL));
    assert_eq!(ok(SOCK_RAW, 0), Err(Errno::EPERM));
    assert_eq!(ok(SOCK_SEQPACKET, 0), Err(Errno::EPROTONOSUPPORT));
    assert_eq!(ok(SOCK_STREAM, IPPROTO_ICMP), Err(Errno::EPROTONOSUPPORT));
    assert_eq!(ok(SOCK_STREAM, 132), Err(Errno::EPROTONOSUPPORT));
    assert_eq!(ok(SOCK_STREAM, 262), Err(Errno::EPROTONOSUPPORT));
    // ICMP echo datagrams by the ping range.
    assert_eq!(ok(SOCK_DGRAM, IPPROTO_ICMP), Ok((SOCK_DGRAM, IPPROTO_ICMP)));
    assert_eq!(
        check_socket(AF_INET, SOCK_DGRAM, IPPROTO_ICMP, no_group),
        Err(Errno::EACCES)
    );
    assert_eq!(
        check_socket(AF_INET6, SOCK_DGRAM, IPPROTO_ICMPV6, any_group).map(|k| k.protocol),
        Ok(IPPROTO_ICMPV6)
    );
    assert_eq!(
        check_socket(AF_INET6, SOCK_DGRAM, IPPROTO_ICMP, any_group),
        Err(Errno::EPROTONOSUPPORT)
    );
}

#[test]
fn the_unix_and_netlink_rows() {
    let unix = |ty| check_socket(AF_UNIX, ty, 99, any_group).map(|k| k.ty);
    assert_eq!(unix(SOCK_STREAM), Ok(SOCK_STREAM));
    assert_eq!(unix(SOCK_SEQPACKET), Ok(SOCK_SEQPACKET));
    // Raw is made datagram; the protocol is the guest's to check.
    assert_eq!(unix(SOCK_RAW), Ok(SOCK_DGRAM));
    assert_eq!(unix(SOCK_RDM), Err(Errno::ESOCKTNOSUPPORT));
    let nl = |ty, p| check_socket(AF_NETLINK, ty, p, any_group);
    assert_eq!(nl(SOCK_STREAM, 4), Err(Errno::ESOCKTNOSUPPORT));
    assert_eq!(nl(SOCK_RAW, 4), Err(Errno::EPROTONOSUPPORT));
    assert_eq!(nl(SOCK_RAW, 9), Err(Errno::EPROTONOSUPPORT));
    assert!(!nl(SOCK_RAW, NETLINK_ROUTE).unwrap().uevent);
    let ue = nl(SOCK_DGRAM, NETLINK_KOBJECT_UEVENT).unwrap();
    assert!(ue.uevent);
    assert_eq!(ue.protocol, NETLINK_ROUTE);
}

#[test]
fn socketpair_answers_as_the_kernel_after_its_first_socket() {
    assert_eq!(check_socketpair(AF_UNIX, 0x100, 0), Err(Errno::EINVAL));
    assert_eq!(
        check_socketpair(AF_MAX, SOCK_STREAM, 0),
        Err(Errno::EAFNOSUPPORT)
    );
    assert_eq!(check_socketpair(AF_INET, SOCK_MAX, 0), Err(Errno::EINVAL));
    assert_eq!(
        check_socketpair(17, SOCK_STREAM, 0),
        Err(Errno::EAFNOSUPPORT)
    );
    assert_eq!(
        check_socketpair(AF_INET, SOCK_STREAM, 263),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        check_socketpair(AF_INET, SOCK_STREAM, 0),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(
        check_socketpair(AF_INET6, SOCK_RAW, 0),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(
        check_socketpair(AF_NETLINK, SOCK_SEQPACKET, 999),
        Err(Errno::ESOCKTNOSUPPORT)
    );
    assert_eq!(check_socketpair(AF_UNIX, SOCK_MAX, 0), Err(Errno::EINVAL));
    assert_eq!(
        check_socketpair(AF_UNIX, SOCK_STREAM, 2),
        Err(Errno::EPROTONOSUPPORT)
    );
    assert_eq!(
        check_socketpair(AF_UNIX, SOCK_RDM, 0),
        Err(Errno::ESOCKTNOSUPPORT)
    );
    assert_eq!(
        check_socketpair(AF_UNIX, SOCK_RAW, 1).map(|k| k.ty),
        Ok(SOCK_DGRAM)
    );
}
