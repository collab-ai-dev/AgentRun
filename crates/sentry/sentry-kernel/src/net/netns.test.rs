use std::sync::Arc;

use super::*;
use crate::fs::fd::{FileKind, OpenFileInit};
use crate::fs::types::FileId;
use crate::testhost::World;

fn file() -> Arc<OpenFile> {
    OpenFile::new(OpenFileInit {
        kind: FileKind::Socket,
        status: 2,
        real: None,
        path: None,
        mount: 0,
        id: FileId::default(),
        object: None,
    })
}

fn v6(last: u8) -> [u8; 16] {
    let mut a = [0; 16];
    (a[0], a[15]) = (if last > 0 { 0xfd } else { 0 }, last);
    a
}

#[test]
fn two_binds_meet_where_they_cover_one_address() {
    let mapped = |a: [u8; 4]| {
        let mut m = [0; 16];
        (m[10], m[11]) = (0xff, 0xff);
        m[12..].copy_from_slice(&a);
        Covered::v6(m, false)
    };
    let v4 = Covered::v4;
    let (any4, any6) = (v4([0; 4]), Covered::v6(v6(0), true));
    let both = Covered::v6(v6(0), false);
    let here = [127, 0, 0, 1];
    for (a, b, meet) in [
        (v4(here), v4(here), true),
        (v4(here), any4, true),
        (v4(here), v4([10, 0, 0, 1]), false),
        (any4, any6, false),
        (any4, both, true),
        (v4(here), both, true),
        (mapped(here), v4(here), true),
        (mapped([0; 4]), v4(here), true),
        (mapped(here), any6, false),
        (Covered::v6(v6(1), false), any4, false),
        (Covered::v6(v6(1), false), Covered::v6(v6(2), false), false),
        (Covered::v6(v6(1), false), any6, true),
        (both, any6, true),
    ] {
        assert_eq!((a.meets(&b), b.meets(&a)), (meet, meet), "{a:?} {b:?}");
    }
}

#[test]
fn a_shared_port_keeps_one_owner_while_its_sockets_live() {
    let mut ports = SharedPorts::default();
    let of = |addr: [u8; 4], owner| PortBind {
        ty: 1,
        covered: Covered::v4(addr),
        port: 80,
        owner,
    };
    let (a, b) = (file(), file());
    for (bind, f) in [(of([0; 4], 1000), &a), (of([127, 0, 0, 1], 1000), &b)] {
        assert!(!ports.others(&bind));
        ports.enter(bind, f);
        ports.enter(bind, f);
    }
    assert_eq!(ports.0.iter().map(|(_, s)| s.len()).sum::<usize>(), 2);
    assert!(ports.others(&of([127, 0, 0, 1], 2000)));
    assert!(ports.others(&of([10, 0, 0, 1], 2000)));
    // Another type or port meets nothing.
    let udp = PortBind {
        ty: 2,
        ..of([0; 4], 2000)
    };
    let next = PortBind {
        port: 81,
        ..of([0; 4], 2000)
    };
    assert!(!ports.others(&udp) && !ports.others(&next));
    drop(a);
    assert!(!ports.others(&of([10, 0, 0, 1], 2000)));
    drop(b);
    assert!(!ports.others(&of([127, 0, 0, 1], 2000)));
    assert!(ports.0.is_empty());
}

#[test]
fn a_made_namespace_asks_its_helper_and_a_failure_lasts() {
    let world = World::new();
    let host = Arc::clone(world.kernel.host());
    let ns = NetNamespace::made(HostFd::new(77, Arc::clone(&host)), None);
    assert!(ns.is_made());
    assert_ne!(ns.tag(), NetNamespace::first().tag());
    assert!(!ns.in_ping_range(0));
    ns.socket(&host, 10, 1, 0).unwrap();
    assert_eq!(ns.socket(&host, 1, 1, 0).err(), Some(Errno::EAFNOSUPPORT));
    world.host.net.fail("netns_socket", Errno::ENETDOWN);
    assert_eq!(ns.socket(&host, 2, 1, 0).err(), Some(Errno::ENETDOWN));
    assert_eq!(ns.socket(&host, 2, 1, 0).err(), Some(Errno::ENETDOWN));
    let q = ns.query_socket(&host);
    assert_eq!(q.err(), Some(Errno::ENETDOWN));
    let first = NetNamespace::first();
    assert!(first.in_ping_range(0) && first.in_ping_range(2_147_483_647));
    assert!(first.query_socket(&host).is_err());
}

#[test]
fn one_query_socket() {
    let world = World::new();
    let host = Arc::clone(world.kernel.host());
    let ns = NetNamespace::made(HostFd::new(77, Arc::clone(&host)), None);
    let a = ns.query_socket(&host).unwrap();
    let b = ns.query_socket(&host).unwrap();
    assert_eq!(a.raw(), b.raw());
}

#[test]
fn a_user_holds_a_part_of_the_places_and_gives_them_back() {
    let world = World::new();
    let make = |user| crate::net::new_namespace(&world.kernel, user);
    let mut held: Vec<_> = (0..USER_PLACES)
        .map(|_| make(Some(1000)).unwrap())
        .collect();
    assert_eq!(make(Some(1000)).err(), Some(Errno::ENOSPC));
    // Another user, and one who may administer the sandbox, find the rest.
    let other = make(Some(1001)).unwrap();
    let admin = make(None).unwrap();
    drop(held.pop());
    held.push(make(Some(1000)).unwrap());
    assert_eq!(make(Some(1000)).err(), Some(Errno::ENOSPC));
    // A namespace the maker refused takes no place.
    drop(held.pop());
    world.host.net.fail("netns_make", Errno::ENOMEM);
    assert_eq!(make(Some(1000)).err(), Some(Errno::ENOMEM));
    held.push(make(Some(1000)).unwrap());
    drop((held, other, admin));
    assert_eq!(world.kernel.net.places.held(), 0);
}

#[test]
fn a_start_allows_as_many_namespaces_at_once_as_it_says() {
    let world = World::with_features(crate::net::features::Features {
        network_namespaces: 2,
        ..Default::default()
    });
    let make = |user| crate::net::new_namespace(&world.kernel, user);
    let admin = make(None).unwrap();
    let user = make(Some(1000)).unwrap();
    assert_eq!(make(None).err(), Some(Errno::ENOSPC));
    assert_eq!(make(Some(1001)).err(), Some(Errno::ENOSPC));
    drop(admin);
    let other = make(Some(1001)).unwrap();
    drop((user, other));
    assert_eq!(world.kernel.net.places.held(), 0);
}
