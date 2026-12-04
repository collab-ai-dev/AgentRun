use std::sync::Arc;

use super::*;
use crate::task::userns::{IdMap, UserNs};

fn value(entries: &[(u16, u32)]) -> Vec<u8> {
    let mut v = 2u32.to_le_bytes().to_vec();
    for &(tag, id) in entries {
        v.extend_from_slice(&tag.to_le_bytes());
        v.extend_from_slice(&6u16.to_le_bytes());
        v.extend_from_slice(&id.to_le_bytes());
    }
    v
}

fn child() -> NsRef {
    let ns = UserNs::child(&None, 0, 0, 0xF000_0100).unwrap();
    // 0..10 inside is 1000..1010 outside.
    ns.set_map(true, IdMap::parse(b"0 1000 10").unwrap())
        .unwrap();
    ns.set_map(false, IdMap::parse(b"0 2000 10").unwrap())
        .unwrap();
    Some(Arc::clone(&ns))
}

#[test]
fn the_ids_of_an_acl_move_between_the_namespaces() {
    let ns = child();
    let mut v = value(&[
        (0x01, u32::MAX),
        (ACL_USER, 1003),
        (ACL_GROUP, 2004),
        (ACL_USER, 7),
    ]);
    ids_out(&ns, &mut v);
    assert_eq!(
        v,
        value(&[
            (0x01, u32::MAX),
            (ACL_USER, 3),
            (ACL_GROUP, 4),
            (ACL_USER, 65_534)
        ])
    );
    let mut w = value(&[(ACL_USER, 3), (ACL_GROUP, 4)]);
    assert_eq!(ids_in(&ns, &mut w), Ok(()));
    assert_eq!(w, value(&[(ACL_USER, 1003), (ACL_GROUP, 2004)]));
    let mut bad = value(&[(ACL_USER, 11)]);
    assert_eq!(ids_in(&ns, &mut bad), Err(Errno::EINVAL));
    // The first namespace reads them as they are.
    let mut same = value(&[(ACL_USER, 1003)]);
    ids_out(&None, &mut same);
    assert_eq!(same, value(&[(ACL_USER, 1003)]));
}
