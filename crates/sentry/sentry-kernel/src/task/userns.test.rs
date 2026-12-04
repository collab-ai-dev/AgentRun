use std::sync::Arc;

use super::*;

fn ext(first: u32, lower: u32, count: u32) -> Extent {
    Extent {
        first,
        lower,
        count,
    }
}

#[test]
fn a_map_parses_digits_only() {
    let m = IdMap::parse(b"0 1000 1\n1 100000 65536\n").unwrap_or_default();
    assert_eq!(m.extents, [ext(0, 1000, 1), ext(1, 100_000, 65_536)]);
    assert_eq!(m.down(0), Some(1000));
    assert_eq!(m.down(2), Some(100_001));
    assert_eq!(m.down(65_537), None);
    assert_eq!(m.up(100_001), Some(2));
    assert_eq!(m.up(999), None);
    // Spaces and tabs between, the text ending at its first NUL.
    assert!(IdMap::parse(b"  0\t1000   1 \0garbage").is_ok());
    for bad in [
        &b""[..],
        b"\n",
        b"0 1000",
        b"0 1000 1 7",
        b"+0 1000 1",
        b"0 -1000 1",
        b"0 1000 0",
        b"4294967295 0 1",
        b"0 4294967295 1",
        b"4294967294 0 2",
        b"0 1000 1\n\n1 2000 1",
        b"0 1000 10\n5 3000 1",
        b"0 1000 10\n20 1005 1",
        b"0 1000 1x",
        b"99999999999 0 1",
    ] {
        assert_eq!(
            IdMap::parse(bad),
            Err(Errno::EINVAL),
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
    // At most 340 lines.
    let mut text = String::new();
    for i in 0..MAX_EXTENTS {
        text.push_str(&format!("{i} {} 1\n", 10_000 + i));
    }
    assert!(IdMap::parse(text.as_bytes()).is_ok());
    text.push_str("999 99999 1\n");
    assert_eq!(IdMap::parse(text.as_bytes()), Err(Errno::EINVAL));
}

#[test]
fn a_range_down_needs_one_extent() {
    let m = IdMap {
        extents: vec![ext(0, 1000, 10), ext(10, 5000, 10)],
    };
    assert_eq!(m.down_range(2, 5), Some(1002));
    assert_eq!(m.down_range(8, 4), None);
    assert_eq!(m.down_range(10, 10), Some(5000));
    assert_eq!(IdMap::identity().down_range(7, 3), Some(7));
}

#[test]
fn capabilities_count_over_the_namespaces_a_line_owns() {
    let child = UserNs::child(&None, 1000, 1000, 0xF100_0001).unwrap_or_else(|e| panic!("{e}"));
    let one = IdMap {
        extents: vec![ext(0, 1000, 1)],
    };
    assert!(child.set_map(true, one.clone()).is_ok());
    assert!(child.set_map(false, one).is_ok());
    let nested = Some(Arc::clone(&child));
    let grandchild =
        UserNs::child(&nested, 1000, 1000, 0xF100_0002).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(child.level(), 1);
    assert_eq!(grandchild.level(), 2);
    let all = u64::MAX;
    // Root of the first namespace holds what it holds everywhere below.
    assert!(capable_over(
        &None,
        0,
        1 << 21,
        &Some(Arc::clone(&grandchild)),
        21
    ));
    assert!(!capable_over(
        &None,
        0,
        0,
        &Some(Arc::clone(&grandchild)),
        21
    ));
    // The owner of a child, from the parent, holds every capability over it.
    assert!(capable_over(&None, 1000, 0, &Some(Arc::clone(&child)), 21));
    assert!(!capable_over(&None, 1001, 0, &Some(Arc::clone(&child)), 21));
    // Inside the child: its own bits, and nothing over the first namespace.
    assert!(capable_over(&nested, 1000, all, &nested, 21));
    assert!(!capable_over(&nested, 1000, 0, &nested, 21));
    assert!(!capable_over(&nested, 1000, all, &None, 21));
    // Over the grandchild from the child: its own bits pass, and its owner too.
    assert!(capable_over(
        &nested,
        5,
        all,
        &Some(Arc::clone(&grandchild)),
        21
    ));
    assert!(capable_over(
        &nested,
        1000,
        0,
        &Some(Arc::clone(&grandchild)),
        21
    ));
    assert!(child.holds(&Some(Arc::clone(&grandchild))));
    assert!(!grandchild.holds(&nested));
}

#[test]
fn a_child_needs_a_mapped_owner_and_room() {
    let child = UserNs::child(&None, 1000, 1000, 0xF100_0003).unwrap_or_else(|e| panic!("{e}"));
    let nested = Some(Arc::clone(&child));
    // No map yet: the owner is not mapped in the child, so it makes no namespace below.
    assert_eq!(
        UserNs::child(&nested, 1000, 1000, 0xF100_0004).map(|_| ()),
        Err(Errno::EPERM)
    );
    assert!(
        child
            .set_map(
                true,
                IdMap {
                    extents: vec![ext(0, 1000, 1)]
                }
            )
            .is_ok()
    );
    assert_eq!(
        child.set_map(true, IdMap::identity()),
        Err(Errno::EPERM),
        "a map is written once"
    );
    assert!(
        child
            .set_map(
                false,
                IdMap {
                    extents: vec![ext(0, 1000, 1)]
                }
            )
            .is_ok()
    );
    assert_eq!(to_kernel_uid(&nested, 0), Some(1000));
    assert_eq!(uid_munged(&nested, 1000), 0);
    assert_eq!(uid_munged(&nested, 0), OVERFLOW_ID);
    assert_eq!(to_kernel_uid(&None, u32::MAX), None);
    // The depth: 32 levels below the first.
    let mut ns: NsRef = None;
    let mut keep = Vec::new();
    for i in 0..MAX_LEVEL {
        let n = UserNs::child(&ns, 0, 0, 0xF200_0000 + u64::from(i))
            .unwrap_or_else(|e| panic!("level {i}: {e}"));
        let _ = n.set_map(true, IdMap::identity());
        let _ = n.set_map(false, IdMap::identity());
        keep.push(Arc::clone(&n));
        ns = Some(n);
    }
    assert_eq!(level(&ns), MAX_LEVEL);
    assert_eq!(
        UserNs::child(&ns, 0, 0, 0xF300_0000).map(|_| ()),
        Err(Errno::ENOSPC)
    );
}

#[test]
fn each_namespace_limits_its_descendants() {
    let mapped = |ns: &Arc<UserNs>| {
        ns.set_map(true, IdMap::parse(b"0 0 1").unwrap()).unwrap();
        ns.set_map(false, IdMap::parse(b"0 0 1").unwrap()).unwrap();
    };
    let a = Some(UserNs::child(&None, 0, 0, 0xF400_0001).unwrap());
    mapped(a.as_ref().unwrap());
    assert_eq!(a.as_ref().unwrap().max(), i32::MAX as u64);
    a.as_ref().unwrap().set_max(1);
    let b = Some(UserNs::child(&a, 0, 0, 0xF400_0002).unwrap());
    mapped(b.as_ref().unwrap());
    // B has room of its own, but A has none left: the refusal takes back B's charge.
    b.as_ref().unwrap().set_max(2);
    assert_eq!(
        UserNs::child(&b, 0, 0, 0xF400_0003).map(|_| ()),
        Err(Errno::ENOSPC)
    );
    assert_eq!(
        UserNs::child(&a, 0, 0, 0xF400_0004).map(|_| ()),
        Err(Errno::ENOSPC)
    );
    // B's end gives A its room back.
    drop(b);
    let again = UserNs::child(&a, 0, 0, 0xF400_0005).unwrap();
    // A first namespace that allows none refuses every child.
    assert_eq!(
        UserNs::child_within(&None, 0, 0, 0xF400_0006, 0).map(|_| ()),
        Err(Errno::ENOSPC)
    );
    drop(again);
}
