use super::*;

#[cfg(not(target_os = "linux"))]
#[test]
fn the_socket_is_unsupported_off_linux() {
    assert!(matches!(
        NetlinkSocket::open(),
        Err(Error::Unsupported { .. })
    ));
}

#[cfg(target_os = "linux")]
#[test]
fn the_socket_finds_loopback() {
    // Linux only: rtnetlink exists only there. Reading a link needs no privilege.
    let mut socket = NetlinkSocket::open().unwrap();
    let index = socket.link_index("lo").unwrap();
    assert!(index >= 1);
    assert!(socket.link_index("no-such-link0").is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn a_refused_request_answers_the_kernels_errno() {
    // Linux only. A link index no link holds is refused (ENODEV), with or without privilege
    // (EPERM): either way the kernel's errno comes back as a typed refusal.
    let mut socket = NetlinkSocket::open().unwrap();
    let request = crate::LinkRequest {
        index: i32::MAX as u32,
        up: Some(true),
        mtu: None,
        ipv6_addr_gen_mode: None,
    };
    assert!(matches!(
        socket.execute(&request),
        Err(Error::Kernel { .. })
    ));
}
