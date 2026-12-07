use std::io::{IoSliceMut, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::thread;

use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};

use super::*;
use crate::event::{Event, ExitStatus};
use crate::frame::{FRAME_BOUND, Frame};
use crate::request::Spawn;

/// The sentry's side of a test: reads whole requests and keeps the descriptors that came.
struct Server {
    stream: UnixStream,
    buffer: FrameBuffer,
    fds: Vec<OwnedFd>,
}

impl Server {
    fn new(stream: UnixStream) -> Server {
        Server {
            stream,
            buffer: FrameBuffer::new(),
            fds: Vec::new(),
        }
    }

    fn request(&mut self) -> (u32, Request) {
        loop {
            if let Some(Frame { id, kind, payload }) = self.buffer.next_frame().unwrap() {
                return (id, Request::decode(kind, payload).unwrap());
            }
            let mut piece = [0u8; 4096];
            let mut space =
                [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_DESCRIPTORS))];
            let mut control = RecvAncillaryBuffer::new(&mut space);
            let got = rustix::net::recvmsg(
                &self.stream,
                &mut [IoSliceMut::new(&mut piece)],
                &mut control,
                RecvFlags::empty(),
            )
            .unwrap();
            for message in control.drain() {
                if let RecvAncillaryMessage::ScmRights(fds) = message {
                    self.fds.extend(fds);
                }
            }
            assert!(got.bytes > 0, "the client closed");
            self.buffer.extend(&piece[..got.bytes]);
        }
    }

    fn send(&mut self, frame: &[u8]) {
        self.stream.write_all(frame).unwrap();
    }

    fn hello(&mut self) {
        let (id, request) = self.request();
        assert_eq!(request, Request::Hello { version: VERSION });
        self.send(&Reply::Hello { version: VERSION }.encode(id));
    }
}

fn pair() -> (UnixStream, Server) {
    let (a, b) = UnixStream::pair().unwrap();
    (a, Server::new(b))
}

#[test]
fn hello_then_a_call_skips_events_and_other_ids() {
    let (stream, mut server) = pair();
    let sentry = thread::spawn(move || {
        server.hello();
        let (id, request) = server.request();
        assert_eq!(id, 2);
        assert_eq!(request, Request::List);
        server.send(&Event::Started { pid: 5 }.encode());
        server.send(&Reply::Done.encode(id + 7));
        server.send(&Reply::List(Vec::new()).encode(id));
        server
    });
    let mut client = ControlClient::hello(stream).unwrap();
    assert_eq!(
        client.call(&Request::List, &[]).unwrap(),
        Reply::List(Vec::new())
    );
    let _server = sentry.join().unwrap();
}

#[test]
fn another_version_is_refused() {
    let (stream, mut server) = pair();
    let sentry = thread::spawn(move || {
        let (id, _) = server.request();
        server.send(&Reply::Hello { version: 7 }.encode(id));
        server
    });
    let got = ControlClient::hello(stream);
    assert!(matches!(got, Err(Error::Version { version: 7, .. })));
    let _server = sentry.join().unwrap();
}

#[test]
fn a_hello_answered_otherwise_is_refused() {
    let (stream, mut server) = pair();
    let sentry = thread::spawn(move || {
        let (id, _) = server.request();
        server.send(&Reply::Failed { errno: 22 }.encode(id));
        server
    });
    let got = ControlClient::hello(stream);
    assert!(matches!(
        got,
        Err(Error::Unexpected {
            kind: Reply::FAILED,
            ..
        })
    ));
    let _server = sentry.join().unwrap();
}

#[test]
fn a_spawn_carries_its_descriptors() {
    let (stream, mut server) = pair();
    let sentry = thread::spawn(move || {
        server.hello();
        let (id, request) = server.request();
        assert_eq!(server.fds.len(), 3);
        let Request::Spawn(spawn) = request else {
            panic!("not a spawn: {request:?}");
        };
        assert_eq!(spawn.targets, [0, 1, 2]);
        server.send(&Reply::Spawned { pid: 2 }.encode(id));
        server
    });
    let mut client = ControlClient::hello(stream).unwrap();
    let (r0, w0) = UnixStream::pair().unwrap();
    let (r1, _w1) = UnixStream::pair().unwrap();
    let spawn = Spawn {
        argv: vec![b"true".to_vec()],
        targets: vec![0, 1, 2],
        ..Spawn::default()
    };
    let fds = [r0.as_fd(), w0.as_fd(), r1.as_fd()];
    let reply = client.call(&Request::Spawn(Box::new(spawn)), &fds).unwrap();
    assert_eq!(reply, Reply::Spawned { pid: 2 });
    let _server = sentry.join().unwrap();
}

#[test]
fn too_many_descriptors_are_refused_before_sending() {
    let (stream, mut server) = pair();
    let sentry = thread::spawn(move || {
        server.hello();
        server
    });
    let mut client = ControlClient::hello(stream).unwrap();
    let (a, _b) = UnixStream::pair().unwrap();
    let fds = vec![a.as_fd(); MAX_DESCRIPTORS + 1];
    let got = client.send(&Request::List, &fds);
    assert!(matches!(
        got,
        Err(Error::TooManyDescriptors { count: 61, .. })
    ));
    let _server = sentry.join().unwrap();
}

#[test]
fn an_oversized_frame_is_read_past() {
    let (stream, mut server) = pair();
    let sentry = thread::spawn(move || {
        server.hello();
        let (id, _) = server.request();
        let length = FRAME_BOUND + 16;
        let mut oversized = length.to_le_bytes().to_vec();
        oversized.resize(4 + length as usize, 0x5a);
        server.send(&oversized);
        server.send(
            &Event::Exited {
                pid: 3,
                status: ExitStatus::Exited(0),
                core: false,
            }
            .encode(),
        );
        server.send(&Reply::Done.encode(id));
        server
    });
    let mut client = ControlClient::hello(stream).unwrap();
    assert_eq!(
        client.call(&Request::Release { pid: 3 }, &[]).unwrap(),
        Reply::Done
    );
    let _server = sentry.join().unwrap();
}

#[test]
fn a_closed_connection_ends_the_wait() {
    let (stream, mut server) = pair();
    let sentry = thread::spawn(move || {
        server.hello();
        let _ = server.request();
        drop(server);
    });
    let mut client = ControlClient::hello(stream).unwrap();
    let got = client.call(&Request::Health, &[]);
    assert!(matches!(got, Err(Error::Closed { .. })));
    sentry.join().unwrap();
}

#[test]
fn events_can_be_read_on_their_own() {
    let (stream, mut server) = pair();
    let sentry = thread::spawn(move || {
        server.hello();
        server.send(&Event::Started { pid: 8 }.encode());
        server
    });
    let mut client = ControlClient::hello(stream).unwrap();
    assert_eq!(
        client.read_incoming().unwrap(),
        Incoming::Event(Event::Started { pid: 8 })
    );
    let mut stream = client.into_stream();
    let _server = sentry.join().unwrap();
    // Nothing else was sent: the stream is empty.
    stream.set_nonblocking(true).unwrap();
    let mut none = [0u8; 1];
    assert!(stream.read(&mut none).is_err());
}

#[test]
fn a_split_client_numbers_on_and_its_reader_keeps_what_came_early() {
    let (stream, mut server) = pair();
    let sentry = thread::spawn(move || {
        server.hello();
        // An event right behind the hello reply, read with it by the client.
        server.send(&Event::Started { pid: 4 }.encode());
        let (id, request) = server.request();
        assert_eq!(id, 2);
        assert_eq!(request, Request::Health);
        server.send(&Reply::Done.encode(id));
        server
    });
    let client = ControlClient::hello(stream).unwrap();
    let (mut sender, mut reader) = client.split().unwrap();
    assert_eq!(sender.next_id(), 2);
    assert_eq!(sender.send(&Request::Health, &[]).unwrap(), 2);
    assert_eq!(sender.next_id(), 3);
    assert_eq!(
        reader.receive().unwrap(),
        Received::Incoming(Incoming::Event(Event::Started { pid: 4 }))
    );
    assert_eq!(
        reader.receive().unwrap(),
        Received::Incoming(Incoming::Reply {
            id: 2,
            reply: Reply::Done
        })
    );
    let _server = sentry.join().unwrap();
}

#[test]
fn a_reader_drops_a_kindless_frame_and_an_unknown_kind() {
    let (stream, mut server) = pair();
    let sentry = thread::spawn(move || {
        server.hello();
        // A length field of 4: an ID and no kind.
        server.send(&[4, 0, 0, 0, 9, 0, 0, 0]);
        server.send(&crate::frame::encode_frame(5, 77, |_| {}));
        // A reply kind whose payload does not read.
        server.send(&crate::frame::encode_frame(6, Reply::SPAWNED, |_| {}));
        server.send(&Reply::Done.encode(7));
        server
    });
    let (_sender, mut reader) = ControlClient::hello(stream).unwrap().split().unwrap();
    assert_eq!(
        reader.receive().unwrap(),
        Received::Dropped { id: 9, kind: None }
    );
    assert_eq!(
        reader.receive().unwrap(),
        Received::Dropped {
            id: 5,
            kind: Some(77)
        }
    );
    assert_eq!(
        reader.receive().unwrap(),
        Received::Dropped {
            id: 6,
            kind: Some(Reply::SPAWNED)
        }
    );
    assert_eq!(
        reader.receive().unwrap(),
        Received::Incoming(Incoming::Reply {
            id: 7,
            reply: Reply::Done
        })
    );
    let _server = sentry.join().unwrap();
}

#[test]
fn a_reader_ends_at_a_short_or_oversized_length_and_at_the_end() {
    for bytes in [
        vec![3u8, 0, 0, 0, 1, 0, 0],
        (FRAME_BOUND + 1).to_le_bytes().to_vec(),
    ] {
        let (stream, mut server) = pair();
        let sentry = thread::spawn(move || {
            server.hello();
            server.send(&bytes);
            server
        });
        let (_sender, mut reader) = ControlClient::hello(stream).unwrap().split().unwrap();
        assert!(matches!(
            reader.receive(),
            Err(Error::Truncated { .. } | Error::FrameTooLarge { .. })
        ));
        let _server = sentry.join().unwrap();
    }
    let (stream, mut server) = pair();
    let sentry = thread::spawn(move || {
        server.hello();
        drop(server);
    });
    let (sender, mut reader) = ControlClient::hello(stream).unwrap().split().unwrap();
    sentry.join().unwrap();
    assert!(matches!(reader.receive(), Err(Error::Closed { .. })));
    sender.shutdown();
}
