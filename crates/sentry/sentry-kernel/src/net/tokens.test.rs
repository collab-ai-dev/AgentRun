use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;
use crate::fs::fd::{FileKind, OpenFileInit};
use crate::fs::types::FileId;
use crate::net::create::Kind;
use crate::net::netns::NetNamespace;
use crate::platform::{Errno, Host};
use crate::testhost::World;

fn unix_file() -> Arc<OpenFile> {
    let half = UnixHalf::new(false);
    let kind = Kind {
        family: 1,
        ty: 1,
        protocol: 0,
        uevent: false,
    };
    let file = OpenFile::new(OpenFileInit {
        kind: FileKind::Socket,
        status: 2,
        real: None,
        path: None,
        mount: 0,
        id: FileId::default(),
        object: Some(Arc::new(Socket::new(
            kind,
            NetNamespace::first(),
            Some(Arc::clone(&half)),
            true,
        ))),
    });
    let _ = half.file.set(Arc::downgrade(&file));
    file
}

fn token(
    host: &Arc<dyn Host>,
    file: Arc<OpenFile>,
    queue: &Arc<OpenFile>,
    n: &mut i32,
) -> FileToken {
    *n += 1;
    FileToken {
        file,
        read_end: HostFd::new(100_000 + *n, Arc::clone(host)),
        uid: 1000,
        queue: Arc::downgrade(half_of(queue).unwrap()),
    }
}

#[test]
fn a_look_keeps_a_reached_chain_and_drops_a_cycle() {
    let world = World::new();
    let host = Arc::clone(world.kernel.host());
    let mut flight = Flight::new();
    let mut n = 0;
    let held = unix_file();
    // A chain of 2,000 sockets that only tokens hold, each in the queue of the one before; the
    // first waits in the held socket's queue.
    let chain: Vec<Arc<OpenFile>> = (0..2000).map(|_| unix_file()).collect();
    let cycle: Vec<Arc<OpenFile>> = (0..2000).map(|_| unix_file()).collect();
    for (i, f) in chain.iter().enumerate() {
        let queue = if i == 0 { &held } else { &chain[i - 1] };
        let t = token(&host, Arc::clone(f), queue, &mut n);
        flight.add((1, n as u64), t);
    }
    for (i, f) in cycle.iter().enumerate() {
        let queue = &cycle[(i + 1999) % 2000];
        let t = token(&host, Arc::clone(f), queue, &mut n);
        flight.add((1, n as u64), t);
    }
    let weak_chain: Vec<_> = chain.iter().map(Arc::downgrade).collect();
    let weak_cycle: Vec<_> = cycle.iter().map(Arc::downgrade).collect();
    drop(chain);
    drop(cycle);
    assert_eq!(flight.len(), 4000);
    assert_eq!(flight.count(1000), 4000);
    assert_eq!(half_of(&held).unwrap().tokens.load(Ordering::SeqCst), 1);
    let (dropped, again) = flight.look(&*host);
    assert_eq!(dropped.len(), 2000);
    assert!(!again);
    drop(dropped);
    assert_eq!(flight.len(), 2000);
    assert_eq!(flight.count(1000), 2000);
    assert!(weak_chain.iter().all(|w| w.strong_count() == 1));
    assert!(weak_cycle.iter().all(|w| w.strong_count() == 0));
    // Once the held socket goes, the guest drops its queue: the first token's read end hangs
    // up, and the look that drops it asks for another, as the chain hangs up after it.
    drop(held);
    world.host.set_ready(100_001, crate::platform::POLLHUP);
    let (dropped, again) = flight.look(&*host);
    assert_eq!(dropped.len(), 1);
    assert!(again);
    drop(dropped);
    assert_eq!(flight.len(), 1999);
}

#[test]
fn a_look_with_no_unheld_socket_drops_only_hung_up_tokens() {
    let world = World::new();
    let host = Arc::clone(world.kernel.host());
    let mut flight = Flight::new();
    let mut n = 0;
    let a = unix_file();
    let b = unix_file();
    flight.add((1, 1), token(&host, Arc::clone(&b), &a, &mut n));
    flight.add((1, 2), token(&host, Arc::clone(&a), &b, &mut n));
    let (dropped, _) = flight.look(&*host);
    assert!(dropped.is_empty());
    // The read end of the first hung up: its message ended with its socket.
    world.host.set_ready(100_001, crate::platform::POLLHUP);
    let (dropped, _) = flight.look(&*host);
    assert_eq!(dropped.len(), 1);
    assert!(flight.peek((1, 2)).is_some());
    assert!(flight.take((1, 2)).is_some());
    assert_eq!(half_of(&a).unwrap().tokens.load(Ordering::SeqCst), 0);
}

#[test]
fn the_oldest_credential_token_names_its_sender_for_a_while_after_the_bound() {
    let world = World::new();
    let host = Arc::clone(world.kernel.host());
    let mut t = CredTokens::new();
    let id = |pid| Identity {
        pid,
        uid: 1,
        gid: 1,
    };
    let first = t.token(&host, id(1)).unwrap();
    let key = host.net_file_key(first.raw()).unwrap();
    assert_eq!(t.token(&host, id(1)).unwrap().raw(), first.raw());
    for p in 2..=SENDERS as i32 {
        t.token(&host, id(p)).unwrap();
    }
    assert_eq!(t.sender(key), Some(id(1)));
    // The 257th sender moves the first to the former tokens: it still names its sender, and its
    // next message takes a new token.
    t.token(&host, id(1000)).unwrap();
    assert_eq!(t.sender(key), Some(id(1)));
    assert_ne!(t.token(&host, id(1)).unwrap().raw(), first.raw());
    for p in 2000..2000 + FORMER as i32 {
        t.token(&host, id(p)).unwrap();
    }
    assert_eq!(t.sender(key), None);
}

#[test]
fn a_namespace_that_only_messages_hold_gives_its_place_to_the_next() {
    let world = World::new();
    let host = Arc::clone(world.kernel.host());
    let make = || crate::net::new_namespace(&world.kernel, Some(1000));
    let mut live: Vec<_> = (0..crate::net::netns::USER_PLACES)
        .map(|_| make().unwrap())
        .collect();
    // A message in the queue of a socket that a message of its peer alone holds, and so round:
    // no process receives either, nor the socket of the namespace beside them.
    let (a, b) = (unix_file(), unix_file());
    let kind = Kind {
        family: 2,
        ty: 1,
        protocol: 0,
        uevent: false,
    };
    let inside = OpenFile::new(OpenFileInit {
        kind: FileKind::Socket,
        status: 2,
        real: None,
        path: None,
        mount: 0,
        id: FileId::default(),
        object: Some(Arc::new(Socket::new(kind, live.pop().unwrap(), None, true))),
    });
    let mut n = 0;
    {
        let mut flight = world.kernel.net.flight.lock();
        flight.add((1, 1), token(&host, Arc::clone(&b), &a, &mut n));
        flight.add((1, 2), token(&host, Arc::clone(&a), &b, &mut n));
        flight.add((1, 3), token(&host, inside, &a, &mut n));
    }
    // While a process holds one of them, the place is taken.
    assert_eq!(make().err(), Some(Errno::ENOSPC));
    assert_eq!(world.kernel.net.flight.lock().len(), 3);
    drop((a, b));
    live.push(make().unwrap());
    assert!(world.kernel.net.flight.lock().is_empty());
    assert_eq!(make().err(), Some(Errno::ENOSPC));
}
