use super::*;

fn unix(path: &[u8]) -> Vec<u8> {
    let mut a = vec![1, 0];
    a.extend_from_slice(path);
    a
}

#[test]
fn unix_addresses_parse_with_their_bounds() {
    assert_eq!(check_len(129), Err(Errno::EINVAL));
    assert_eq!(check_len(-1), Err(Errno::EINVAL));
    assert_eq!(check_len(128), Ok(128));
    assert_eq!(parse_unix(&[1, 0], true), Ok(UnixAddr::Autobind));
    assert_eq!(parse_unix(&[1, 0], false), Err(Errno::EINVAL));
    assert_eq!(parse_unix(&[2, 0, b'a'], false), Err(Errno::EINVAL));
    assert_eq!(parse_unix(&unix(&[b'a'; 109]), false), Err(Errno::EINVAL));
    assert_eq!(
        parse_unix(&unix(b"/tmp/s\0junk"), false),
        Ok(UnixAddr::Path(b"/tmp/s".to_vec()))
    );
    assert_eq!(
        parse_unix(&unix(b"\0name\0x"), false),
        Ok(UnixAddr::Abstract(b"name\0x".to_vec()))
    );
}

#[test]
fn abstract_names_of_a_made_namespace_carry_its_tag() {
    let g = guest_abstract(b"sock", 0xF000_0005, true).unwrap();
    assert_eq!(&g[..3], &[1, 0, 0]);
    assert_eq!(&g[3..11], &tag(0xF000_0005));
    assert_eq!(&g[11..], b"sock");
    // The socket's own namespace strips its tag; another's stays.
    assert_eq!(tenant_address(&g, 0xF000_0005), unix(b"\0sock"));
    assert_eq!(tenant_address(&g, 0xF000_0006), g);
    // The first namespace leaves a name as it is, but tags one that starts with the mark.
    assert_eq!(
        guest_abstract(b"sock", FIRST, false).unwrap(),
        unix(b"\0sock")
    );
    let forged = [&MARK[..], &[5, 0, 0, 0xF0], b"x"].concat();
    let g = guest_abstract(&forged, FIRST, false).unwrap();
    assert_eq!(&g[3..11], &tag(FIRST));
    assert_eq!(
        tenant_address(&g, FIRST),
        unix(&[&[0u8][..], &forged].concat())
    );
    // A name past 110 bytes with its tag answers EINVAL.
    assert!(guest_abstract(&[b'a'; 100], 1, true).is_err());
    assert!(guest_abstract(&[b'a'; 99], 1, true).is_ok());
}

const FIRST: u32 = 0xF000_0000;

#[test]
fn an_autobind_of_a_made_namespace_takes_the_tag_and_five_digits() {
    let a = autobind_name(7, 0x123_4567);
    assert_eq!(&a[3..11], &tag(7));
    assert_eq!(&a[11..], b"34567");
    assert_eq!(path_address(b"/x"), vec![1, 0, b'/', b'x', 0]);
}
