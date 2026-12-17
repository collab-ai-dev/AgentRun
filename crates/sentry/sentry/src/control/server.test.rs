use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::time::Duration;

use agentrun_sentry_control::{ControlClient, Event, Incoming, Reply, Request, Spawn};
use agentrun_sentry_kernel::log::Silent;

use super::*;
use crate::control::session::tests::Fake;

fn server(fake: Arc<Fake>) -> Arc<Server> {
    Server::new(
        fake,
        Arc::new(Broadcast::default()),
        Arc::new(Silent),
        rustix::process::getuid().as_raw(),
    )
}

fn client(server: &Arc<Server>) -> ControlClient {
    let (a, b) = UnixStream::pair().unwrap();
    a.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    server.connection(b);
    ControlClient::hello(a).unwrap()
}

#[test]
fn a_spawn_carries_its_descriptors_and_the_next_request_keeps_its_own() {
    let fake = Arc::new(Fake::default());
    let s = server(Arc::clone(&fake));
    let mut c = client(&s);
    let (x, y) = UnixStream::pair().unwrap();
    let spawn = Spawn {
        argv: vec![b"/bin/true".to_vec()],
        targets: vec![0],
        ..Spawn::default()
    };
    let r = c
        .call(
            &Request::Spawn(Box::new(spawn.clone())),
            &[x.as_fd(), y.as_fd()],
        )
        .unwrap();
    assert_eq!(r, Reply::Spawned { pid: 101 });
    let r = c.call(&Request::Spawn(Box::new(spawn)), &[]).unwrap();
    assert_eq!(
        r,
        Reply::Spawned { pid: 102 },
        "the second spawn took the left descriptor"
    );
    let spawned = fake.spawned.lock();
    assert_eq!(spawned[0].1.len(), 1);
    assert_eq!(spawned[1].1.len(), 1);
}

#[test]
fn events_reach_connections_that_said_hello_and_not_one_that_left() {
    let fake = Arc::new(Fake::default());
    let s = server(fake);
    let mut first = client(&s);
    let second = client(&s);
    for _ in 0..200 {
        if s.broadcast.listeners() == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(s.broadcast.listeners(), 2);
    drop(second);
    for _ in 0..200 {
        if s.broadcast.listeners() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        s.broadcast.listeners(),
        1,
        "a connection that left hears no later event"
    );
    s.broadcast.send(&Event::Started { pid: 7 });
    assert_eq!(
        first.read_incoming().unwrap(),
        Incoming::Event(Event::Started { pid: 7 })
    );
}

#[test]
fn a_tied_process_ends_with_its_connection() {
    let fake = Arc::new(Fake::default());
    let s = server(Arc::clone(&fake));
    let mut c = client(&s);
    let spawn = Spawn {
        tied: true,
        held: true,
        ..Spawn::default()
    };
    assert!(matches!(
        c.call(&Request::Spawn(Box::new(spawn)), &[]).unwrap(),
        Reply::Spawned { pid: 101 }
    ));
    drop(c);
    for _ in 0..400 {
        if fake.calls.lock().iter().any(|c| c == "drop-tied 101") {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the tied process was not ended");
}

#[test]
fn a_first_frame_that_is_no_hello_drops_the_connection_with_no_reply() {
    let fake = Arc::new(Fake::default());
    let s = server(fake);
    let (mut a, b) = UnixStream::pair().unwrap();
    a.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s.connection(b);
    a.write_all(&Request::List.encode(1)).unwrap();
    let mut buf = [0u8; 16];
    assert_eq!(std::io::Read::read(&mut a, &mut buf).unwrap(), 0);
}

#[test]
fn the_peer_of_a_pair_of_this_process_is_its_own_user() {
    let (a, b) = UnixStream::pair().unwrap();
    let me = rustix::process::getuid().as_raw();
    assert_eq!(peer_uid(&a), Some(me));
    assert_eq!(peer_uid(&b), Some(me));
}
