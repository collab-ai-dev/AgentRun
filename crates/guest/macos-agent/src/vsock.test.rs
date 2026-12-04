use super::*;

#[test]
fn a_failed_accept_waits_10_ms_doubling_to_1_s() {
    assert_eq!(accept_pause(1), Duration::from_millis(10));
    assert_eq!(accept_pause(2), Duration::from_millis(20));
    assert_eq!(accept_pause(7), Duration::from_millis(640));
    assert_eq!(accept_pause(8), Duration::from_millis(1000));
    assert_eq!(accept_pause(100), Duration::from_millis(1000));
}

#[test]
fn the_ports_are_the_wires() {
    assert_eq!(
        (AGENT_PORT, FORWARD_PORT, MANAGEMENT_PORT),
        (1024, 1025, 1026)
    );
    assert_eq!(HOST_CID, 2);
}

#[cfg(target_os = "macos")]
#[test]
fn a_vsock_address_carries_its_length_family_cid_and_port() {
    let address = macos::address(libc::VMADDR_CID_ANY, 1024);
    assert_eq!(
        usize::from(address.svm_len),
        std::mem::size_of::<libc::sockaddr_vm>()
    );
    assert_eq!(i32::from(address.svm_family), libc::AF_VSOCK);
    let (cid, port) = (address.svm_cid, address.svm_port);
    assert_eq!((cid, port), (libc::VMADDR_CID_ANY, 1024));
}
