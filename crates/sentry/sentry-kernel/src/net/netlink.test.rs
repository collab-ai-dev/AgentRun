use super::*;

const REQ_DUMP: u16 = 0x301;

fn msg(ty: u16, flags: u16, body: &[u8]) -> Vec<u8> {
    let mut m = Vec::new();
    m.extend_from_slice(&((16 + body.len()) as u32).to_le_bytes());
    m.extend_from_slice(&ty.to_le_bytes());
    m.extend_from_slice(&flags.to_le_bytes());
    m.extend_from_slice(&7u32.to_le_bytes());
    m.extend_from_slice(&0u32.to_le_bytes());
    m.extend_from_slice(body);
    m.resize(align4(m.len()), 0);
    m
}

fn attr(ty: u16, v: &[u8]) -> Vec<u8> {
    let mut a = Vec::new();
    a.extend_from_slice(&((4 + v.len()) as u16).to_le_bytes());
    a.extend_from_slice(&ty.to_le_bytes());
    a.extend_from_slice(v);
    a.resize(align4(a.len()), 0);
    a
}

fn ty_of(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[4], b[5]])
}

#[test]
fn listed_reads_pass_byte_for_byte() {
    // A link dump by name, an address dump, a route get with its attributes.
    let mut link = vec![0u8; 16];
    link.extend(attr(3, b"eth0\0"));
    link.extend(attr(29, &1u32.to_le_bytes()));
    let route = {
        let mut b = vec![2, 32, 0, 0, 254, 0, 0, 0, 0, 0, 0, 0];
        b.extend(attr(1, &[10, 0, 0, 1]));
        b.extend(attr(25, &1000u32.to_le_bytes()));
        b
    };
    for m in [
        msg(RTM_GETLINK, REQ_DUMP, &link),
        msg(RTM_GETADDR, REQ_DUMP, &[10, 0, 0, 0, 0, 0, 0, 0]),
        msg(RTM_GETROUTE, 1, &route),
        msg(RTM_GETNEIGH, REQ_DUMP, &[2; 12]),
        msg(RTM_GETRULE, REQ_DUMP, &[0; 12]),
    ] {
        let r = rewrite(&m);
        assert_eq!(r.bytes, m, "type {}", ty_of(&m));
        assert_eq!(r.reads_refused, 0);
    }
}

#[test]
fn a_family_only_body_is_the_older_dump() {
    let r = rewrite(&msg(RTM_GETLINK, REQ_DUMP, &[17]));
    let mut want = msg(RTM_GETLINK, REQ_DUMP, &[17]);
    want[0] = 17;
    assert_eq!(r.bytes, want);
    // Four bytes of rtgenmsg with attributes after them.
    let mut body = vec![2, 9, 9, 9];
    body.extend(attr(29, &1u32.to_le_bytes()));
    let r = rewrite(&msg(RTM_GETLINK, REQ_DUMP, &body));
    let mut expect = vec![2, 0, 0, 0];
    expect.extend(attr(29, &1u32.to_le_bytes()));
    assert_eq!(r.bytes, msg(RTM_GETLINK, REQ_DUMP, &expect));
}

#[test]
fn reads_off_the_list_are_refused() {
    // RTA_IIF, an unknown family, an unknown read, a value too long.
    let mut iif = vec![2u8; 12];
    iif.extend(attr(3, &1u32.to_le_bytes()));
    let mut long = vec![0u8; 16];
    long.extend(attr(3, &[b'a'; 129]));
    for m in [
        msg(RTM_GETROUTE, 1, &iif),
        msg(RTM_GETADDR, REQ_DUMP, &[17, 0, 0, 0, 0, 0, 0, 0]),
        msg(42, 0x305, &[0; 8]),
        msg(RTM_GETLINK, REQ_DUMP, &long),
    ] {
        let r = rewrite(&m);
        assert_eq!(r.reads_refused, 1);
        assert_eq!(r.bytes.len(), 16);
        assert_eq!(ty_of(&r.bytes), REFUSED);
        assert_eq!(
            u16::from_le_bytes([r.bytes[6], r.bytes[7]]),
            u16::from_le_bytes([m[6], m[7]]) & READ_FLAGS
        );
    }
}

#[test]
fn a_link_info_is_written_anew() {
    let mut body = vec![0u8; 16];
    body.extend(attr(18 | 0x8000, &attr(1, b"veth")));
    let r = rewrite(&msg(RTM_GETLINK, REQ_DUMP, &body));
    assert_eq!(r.reads_refused, 0);
    assert_eq!(r.bytes, msg(RTM_GETLINK, REQ_DUMP, &body));
    let mut bad = vec![0u8; 16];
    bad.extend(attr(18, &attr(2, b"x")));
    assert_eq!(rewrite(&msg(RTM_GETLINK, REQ_DUMP, &bad)).reads_refused, 1);
}

#[test]
fn changes_and_control_messages_keep_their_header_alone() {
    let r = rewrite(&msg(RTM_NEWLINK, 0x5, &[2, 1, 2, 3, 4, 5, 6, 7]));
    assert_eq!(r.changes_refused, 1);
    assert_eq!(r.bytes.len(), 20);
    assert_eq!(
        u32::from_le_bytes([r.bytes[0], r.bytes[1], r.bytes[2], r.bytes[3]]),
        17
    );
    assert_eq!(r.bytes[16], 2);
    // A control type, a message without NLM_F_REQUEST, an empty body.
    for m in [
        msg(3, 1, &[1, 2, 3, 4]),
        msg(RTM_GETLINK, 0, &[0; 16]),
        msg(RTM_GETLINK, 1, &[]),
    ] {
        let r = rewrite(&m);
        assert_eq!(r.bytes.len(), 16);
        assert_eq!(&r.bytes[4..16], &m[4..16]);
    }
}

#[test]
fn the_walk_stops_at_a_short_or_long_length() {
    let mut m = msg(RTM_GETRULE, REQ_DUMP, &[0; 12]);
    m.extend_from_slice(&[0xff; 15]);
    assert_eq!(rewrite(&m).bytes.len(), 28);
    let mut bad = msg(RTM_GETRULE, REQ_DUMP, &[0; 12]);
    bad[0] = 200;
    assert!(rewrite(&bad).bytes.is_empty());
}

#[test]
fn bubblewraps_loopback_requests_become_no_ops() {
    let mut link = vec![0u8; 16];
    link[4..8].copy_from_slice(&1i32.to_le_bytes());
    link[8..12].copy_from_slice(&1u32.to_le_bytes());
    link[12..16].copy_from_slice(&1u32.to_le_bytes());
    let noop = loopback_noop(&msg(RTM_NEWLINK, 5, &link)).unwrap();
    assert_eq!(ty_of(&noop), NLMSG_NOOP);
    let mut named = link.clone();
    named[4..8].copy_from_slice(&0i32.to_le_bytes());
    named.extend(attr(3, b"lo\0"));
    assert!(loopback_noop(&msg(RTM_NEWLINK, 5, &named)).is_some());
    let mut other = link.clone();
    other[4..8].copy_from_slice(&2i32.to_le_bytes());
    assert!(loopback_noop(&msg(RTM_NEWLINK, 5, &other)).is_none());
    let mut down = link.clone();
    down[8..12].copy_from_slice(&3u32.to_le_bytes());
    down[12..16].copy_from_slice(&3u32.to_le_bytes());
    assert!(loopback_noop(&msg(RTM_NEWLINK, 5, &down)).is_none());
    let mut addr = vec![2u8, 8, 0x80, 254, 1, 0, 0, 0];
    addr.extend(attr(2, &[127, 0, 0, 1]));
    addr.extend(attr(3, b"lo"));
    assert!(loopback_noop(&msg(RTM_NEWADDR, 5, &addr)).is_some());
    let mut wrong = vec![2u8, 8, 0, 254, 1, 0, 0, 0];
    wrong.extend(attr(2, &[127, 0, 0, 2]));
    assert!(loopback_noop(&msg(RTM_NEWADDR, 5, &wrong)).is_none());
    // Two messages are not one request.
    let mut two = msg(RTM_NEWLINK, 5, &link);
    two.extend(msg(RTM_NEWLINK, 5, &link));
    assert!(loopback_noop(&two).is_none());
}

#[test]
fn binds_and_groups() {
    assert_eq!(check_route_bind(&[16, 0, 0, 0]), Err(Errno::EINVAL));
    assert_eq!(check_route_bind(&address(5, 0)[..11]), Err(Errno::EINVAL));
    let mut a = address(5, 0x551);
    assert_eq!(check_route_bind(&a), Ok((5, 0x551)));
    a[8] = 0x2;
    assert_eq!(check_route_bind(&a), Err(Errno::EPERM));
    a[0] = 1;
    assert_eq!(check_route_bind(&a), Err(Errno::EINVAL));
    for g in [1u32, 5, 7, 9, 11] {
        assert_eq!(check_route_group(&g.to_le_bytes()), Ok(g));
    }
    assert_eq!(check_route_group(&2u32.to_le_bytes()), Err(Errno::EPERM));
    assert_eq!(check_route_group(&39u32.to_le_bytes()), Err(Errno::EPERM));
    assert_eq!(check_route_group(&40u32.to_le_bytes()), Err(Errno::EINVAL));
    assert_eq!(check_route_group(&0u32.to_le_bytes()), Err(Errno::EINVAL));
    assert_eq!(check_route_group(&[1, 0]), Err(Errno::EINVAL));
    assert_eq!(check_uevent_group(&32u32.to_le_bytes()), Ok(32));
    assert_eq!(check_uevent_group(&33u32.to_le_bytes()), Err(Errno::EINVAL));
    assert_eq!(check_uevent_dest(&address(0, 0)), Ok(()));
    assert_eq!(check_uevent_dest(&address(0, 1)), Err(Errno::EPERM));
    assert_eq!(check_uevent_dest(&address(0, 0)[..8]), Err(Errno::EINVAL));
}
