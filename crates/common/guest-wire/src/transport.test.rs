use super::*;

#[test]
fn the_ports_and_cids_are_fixed() {
    assert_eq!((GUEST_CID, HOST_CID), (3, 2));
    assert_eq!(
        (AGENT_PORT, FORWARD_PORT, MANAGEMENT_PORT),
        (1024, 1025, 1026)
    );
    assert_eq!(connect_line(AGENT_PORT), "CONNECT 1024\n");
}

#[test]
fn a_connect_reply_names_the_host_port() {
    assert_eq!(
        parse_connect_reply(b"OK 1073741824\n").unwrap(),
        1_073_741_824
    );
    assert_eq!(parse_connect_reply(b"OK 0\n").unwrap(), 0);
    for bad in [
        &b"OK 1"[..],
        b"OK \n",
        b"ok 1\n",
        b"ERR 1\n",
        b"OK -1\n",
        b"OK 1 2\n",
        b"OK 99999999999\n",
        b"OK 4294967296\n",
        b"OK 000000000000000000000000001\n",
        b"\n",
    ] {
        assert!(
            parse_connect_reply(bad).is_err(),
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
}

#[test]
fn a_connect_line_names_the_guest_port() {
    assert_eq!(parse_connect_line(b"CONNECT 1024\n").unwrap(), AGENT_PORT);
    assert_eq!(
        parse_connect_line(connect_line(FORWARD_PORT).as_bytes()).unwrap(),
        FORWARD_PORT
    );
    assert_eq!(connect_reply(7), "OK 7\n");
    assert_eq!(parse_connect_reply(connect_reply(7).as_bytes()).unwrap(), 7);
    for bad in [
        &b"CONNECT 1024"[..],
        b"CONNECT \n",
        b"connect 1024\n",
        b"CONNECT -1\n",
        b"CONNECT 1 2\n",
        b"CONNECT 4294967296\n",
        b"CONNECT 0000000000000000000000001024\n",
        b"\n",
    ] {
        assert!(
            parse_connect_line(bad).is_err(),
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
}
