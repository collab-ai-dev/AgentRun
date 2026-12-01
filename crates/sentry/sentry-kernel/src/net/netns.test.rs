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

#[test]
fn a_shared_port_keeps_one_owner_while_its_sockets_live() {
    let world = World::new();
    let ns = NetNamespace::made(HostFd::new(77, Arc::clone(world.kernel.host())));
    let bind = |addr: &[u8], owner, f: &Arc<OpenFile>| {
        ns.bind_shared(
            PortBind {
                family: 2,
                ty: 1,
                addr,
                port: 80,
                owner,
            },
            f,
            || Ok(()),
        )
    };
    let a = file();
    bind(&[0; 4], 1000, &a).unwrap();
    let b = file();
    bind(&[127, 0, 0, 1], 1000, &b).unwrap();
    let c = file();
    assert_eq!(bind(&[127, 0, 0, 1], 2000, &c), Err(Errno::EADDRINUSE));
    assert_eq!(bind(&[10, 0, 0, 1], 2000, &c), Err(Errno::EADDRINUSE));
    // Another type or port meets nothing.
    ns.bind_shared(
        PortBind {
            family: 2,
            ty: 2,
            addr: &[0; 4],
            port: 80,
            owner: 2000,
        },
        &c,
        || Ok(()),
    )
    .unwrap();
    drop(a);
    drop(b);
    bind(&[127, 0, 0, 1], 2000, &c).unwrap();
    // A refused guest bind joins nothing.
    let d = file();
    assert_eq!(
        ns.bind_shared(
            PortBind {
                family: 2,
                ty: 1,
                addr: &[1, 2, 3, 4],
                port: 81,
                owner: 1,
            },
            &d,
            || Err(Errno::EADDRNOTAVAIL),
        ),
        Err(Errno::EADDRNOTAVAIL)
    );
}

#[test]
fn a_made_namespace_asks_its_helper_and_a_failure_lasts() {
    let world = World::new();
    let host = Arc::clone(world.kernel.host());
    let ns = NetNamespace::made(HostFd::new(77, Arc::clone(&host)));
    assert!(ns.is_made());
    assert_ne!(ns.id(), FIRST_ID);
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
    let ns = NetNamespace::made(HostFd::new(77, Arc::clone(&host)));
    let a = ns.query_socket(&host).unwrap();
    let b = ns.query_socket(&host).unwrap();
    assert_eq!(a.raw(), b.raw());
}
