use super::*;

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn the_vectors() {
    let mount = TmpfsRequest {
        op: *TMPFS_MOUNT,
        attrs: 0x11,
        name: "m12".into(),
        options: "size=1m".into(),
    };
    let b = mount.encode().unwrap();
    assert_eq!(b, hex("6d6b746d 11000000 0300 6d3132 73697a653d316d"));
    assert_eq!(b.len(), 20);
    assert_eq!(TmpfsRequest::decode(&b).unwrap(), mount);
    let unmount = TmpfsRequest {
        op: *TMPFS_UNMOUNT,
        attrs: 0,
        name: "m12".into(),
        options: String::new(),
    };
    assert_eq!(
        unmount.encode().unwrap(),
        hex("756d746d 00000000 0300 6d3132")
    );
    let copy = MountRequest {
        op: *MOUNT_COPY,
        set: ATTR_RDONLY,
        clear: 0,
    };
    assert_eq!(
        copy.encode().unwrap().to_vec(),
        hex("63706d74 01000000 00000000")
    );
    assert_eq!(MountRequest::decode(&copy.encode().unwrap()).unwrap(), copy);
    assert_eq!(copy.fds(), 2);
}

#[test]
fn refusals() {
    let ok = TmpfsRequest {
        op: *TMPFS_MOUNT,
        attrs: 0,
        name: "a".into(),
        options: "size=1m,,mode=700".into(),
    };
    assert!(ok.valid());
    for bad in [
        TmpfsRequest {
            attrs: 0x40,
            ..ok.clone()
        },
        TmpfsRequest {
            name: String::new(),
            ..ok.clone()
        },
        TmpfsRequest {
            name: "a/b".into(),
            ..ok.clone()
        },
        TmpfsRequest {
            name: "a".repeat(65),
            ..ok.clone()
        },
        TmpfsRequest {
            options: "exec".into(),
            ..ok.clone()
        },
        TmpfsRequest {
            options: "ro".into(),
            ..ok.clone()
        },
        TmpfsRequest {
            op: *TMPFS_UNMOUNT,
            attrs: 1,
            ..ok.clone()
        },
        TmpfsRequest {
            op: *b"xxxx",
            ..ok.clone()
        },
    ] {
        assert_eq!(bad.encode(), Err(Errno::EINVAL), "{bad:?}");
    }
    let rc = TmpfsRequest {
        op: *TMPFS_RECONFIGURE,
        attrs: 0,
        name: "a".into(),
        options: "ro,size=2m".into(),
    };
    assert!(rc.valid());
    assert_eq!(TmpfsRequest::decode(&[0; 9]), Err(Errno::EINVAL));
    let mut past = ok.encode().unwrap();
    past[8] = 60;
    assert_eq!(TmpfsRequest::decode(&past[..12]), Err(Errno::EINVAL));
    assert!(
        MountRequest {
            op: *MOUNT_CHANGE,
            set: 1,
            clear: 1
        }
        .encode()
        .is_err()
    );
    assert!(
        MountRequest {
            op: *MOUNT_CHANGE,
            set: 2,
            clear: 0
        }
        .encode()
        .is_err()
    );
    assert_eq!(
        parse_status(&status(Some(Errno::ENOSPC))),
        Ok(Some(Errno::ENOSPC))
    );
    assert_eq!(parse_status(&status(None)), Ok(None));
    assert_eq!(parse_status(&[0; 3]), Err(Errno::EINVAL));
    assert_eq!(
        parse_socket_request(&socket_request(10, 1, 6)),
        Ok((10, 1, 6))
    );
    assert_eq!(parse_socket_request(&[0; 16]), Err(Errno::EINVAL));
}
