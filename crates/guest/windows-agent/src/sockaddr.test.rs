use super::*;

#[test]
fn an_address_is_twelve_little_endian_bytes() {
    let address = VsockAddress {
        family: DEFAULT_FAMILY,
        port: 1024,
        cid: 2,
    };
    let bytes = address.encode();
    assert_eq!(bytes, [40, 0, 0, 0, 0, 4, 0, 0, 2, 0, 0, 0]);
    assert_eq!(VsockAddress::decode(DEFAULT_FAMILY, &bytes), Some(address));
}

#[test]
fn a_decode_refuses_another_size_or_family() {
    let bytes = VsockAddress::listener(DEFAULT_FAMILY, 1026).encode();
    assert_eq!(
        VsockAddress::decode(DEFAULT_FAMILY, &bytes).map(|a| a.cid),
        Some(CID_ANY)
    );
    assert_eq!(VsockAddress::decode(41, &bytes), None);
    assert_eq!(VsockAddress::decode(DEFAULT_FAMILY, &bytes[..11]), None);
    let mut linux = bytes.to_vec();
    linux.extend([0; 4]);
    assert_eq!(VsockAddress::decode(DEFAULT_FAMILY, &linux), None);
}

#[test]
fn only_the_host_is_served() {
    let peer = |cid| VsockAddress {
        family: DEFAULT_FAMILY,
        port: 5000,
        cid,
    };
    assert!(peer(2).is_host());
    assert!(!peer(3).is_host());
    assert!(!peer(1).is_host());
}

#[test]
fn the_provider_is_known_by_its_protocol_name() {
    assert!(is_vsock_provider("VirtIO Socket"));
    assert!(is_vsock_provider("viosock provider"));
    assert!(is_vsock_provider("AF_VSOCK"));
    assert!(!is_vsock_provider("MSAFD Tcpip [TCP/IP]"));
    assert!(!is_vsock_provider("Hyper-V RAW"));
}
