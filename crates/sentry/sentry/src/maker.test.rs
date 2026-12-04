use super::*;

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn mount_requests_round_trip_both_codes() {
    let copy = MountRequest {
        copy: true,
        set: 1,
        clear: 0,
    };
    assert_eq!(
        copy.encode().unwrap().to_vec(),
        hex("63706d74 01000000 00000000")
    );
    assert_eq!(MountRequest::decode(&copy.encode().unwrap()), Some(copy));
    let change = MountRequest {
        copy: false,
        set: 8,
        clear: 1,
    };
    assert_eq!(
        MountRequest::decode(&change.encode().unwrap()),
        Some(change)
    );
    assert_eq!((copy.descriptors(), change.descriptors()), (3, 2));
}

#[test]
fn bad_mount_requests_are_refused() {
    for (set, clear) in [(2, 0), (0, 4), (1, 1), (9, 8)] {
        let r = MountRequest {
            copy: true,
            set,
            clear,
        };
        assert_eq!(r.encode(), None);
    }
    let good = MountRequest {
        copy: true,
        set: 0,
        clear: 0,
    }
    .encode()
    .unwrap();
    assert_eq!(MountRequest::decode(&good[..11]), None);
    let mut longer = good.to_vec();
    longer.push(0);
    assert_eq!(MountRequest::decode(&longer), None);
    let mut other = good;
    other[..4].copy_from_slice(b"mkns");
    assert_eq!(MountRequest::decode(&other), None);
    let mut bits = good;
    bits[4] = 2;
    assert_eq!(MountRequest::decode(&bits), None);
}

#[test]
fn tmpfs_requests_match_their_vectors() {
    let mount = TmpfsRequest {
        op: TmpfsOp::Mount,
        attrs: 0x11,
        name: "m12".into(),
        options: "size=1m".into(),
    };
    let b = mount.encode().unwrap();
    assert_eq!(b, hex("6d6b746d 11000000 0300 6d3132 73697a653d316d"));
    assert_eq!(b.len(), 20);
    assert_eq!(TmpfsRequest::decode(&b), Some(mount));
    let unmount = TmpfsRequest {
        op: TmpfsOp::Unmount,
        attrs: 0,
        name: "m12".into(),
        options: String::new(),
    };
    assert_eq!(
        unmount.encode().unwrap(),
        hex("756d746d 00000000 0300 6d3132")
    );
    assert_eq!(
        TmpfsRequest::decode(&hex("756d746d 00000000 0400 6d3132")),
        None
    );
    let bad_key = TmpfsRequest {
        options: "exec".into(),
        ..unmount.clone()
    };
    assert_eq!(bad_key.encode(), None);
    let ro = TmpfsRequest {
        op: TmpfsOp::Reconfigure,
        options: "ro,size=2m".into(),
        ..unmount
    };
    assert!(ro.encode().is_some());
}

#[test]
fn statuses() {
    assert_eq!(read_status(&status(0)), Some(0));
    assert_eq!(read_status(&status(22)), Some(22));
    assert_eq!(read_status(&status(-1)), None);
    assert_eq!(read_status(&[0, 0]), None);
}

#[test]
fn socket_requests_round_trip_and_a_helper_makes_its_kinds_alone() {
    let b = socket_request(2, 1 | 0x800, 6);
    assert_eq!(b.len(), 16);
    assert_eq!(read_socket_request(&b), Some((2, 0x801, 6)));
    assert_eq!(read_socket_request(&b[..15]), None);
    assert_eq!(read_socket_request(&[0u8; 16]), None);
    // IPv4 and IPv6 stream and datagram, netlink raw and datagram.
    for (f, t, p) in [
        (2, 1, 0),
        (2, 1, 6),
        (2, 2, 17),
        (10, 1 | 0x8_0800, 0),
        (10, 2, 0),
        (16, 3, 0),
        (16, 2, 0),
    ] {
        assert!(helper_makes(f, t, p), "{f} {t} {p}");
    }
    for (f, t, p) in [
        (1, 1, 0),
        (2, 1, 17),
        (2, 3, 1),
        (10, 5, 0),
        (16, 3, 9),
        (17, 3, 0),
    ] {
        assert!(!helper_makes(f, t, p), "{f} {t} {p}");
    }
}

#[test]
fn tmpfs_options_split_into_keys_and_values() {
    let got: Vec<(&str, Option<&str>)> = tmpfs_options("size=1m,,noswap,mode=0755,").collect();
    assert_eq!(
        got,
        [
            ("size", Some("1m")),
            ("noswap", None),
            ("mode", Some("0755"))
        ]
    );
    assert_eq!(tmpfs_options("").count(), 0);
}

#[test]
fn an_answer_is_done_refused_or_broken() {
    let ok = status(0);
    let busy = status(16);
    // A descriptor where one is due, none where none is.
    assert_eq!(outcome(Some(&ok), true, true), Outcome::Done);
    assert_eq!(outcome(Some(&ok), false, false), Outcome::Done);
    // A positive status with no descriptor: that errno; the channel stays.
    assert_eq!(outcome(Some(&busy), false, true), Outcome::Refused(16));
    assert_eq!(outcome(Some(&busy), false, false), Outcome::Refused(16));
    // Status 0 without its descriptor, a status with one, a wrong size, no answer.
    assert_eq!(outcome(Some(&ok), false, true), Outcome::Broken);
    assert_eq!(outcome(Some(&busy), true, true), Outcome::Broken);
    assert_eq!(outcome(Some(&[0u8; 5]), true, true), Outcome::Broken);
    assert_eq!(
        outcome(Some(&(-1i32).to_le_bytes()), false, false),
        Outcome::Broken
    );
    assert_eq!(outcome(None, false, true), Outcome::Broken);
}
