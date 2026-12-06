//! A sentry's side of the control channel, for tests: reads whole requests with the descriptors
//! that came, and sends replies and events.

use std::io::{IoSliceMut, Write as _};
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;

use agentrun_sentry_control::{Event, FrameBuffer, MAX_DESCRIPTORS, Reply, Request, VERSION};
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};

/// The sentry's end of one connection.
pub struct FakeSentry {
    pub stream: UnixStream,
    buffer: FrameBuffer,
    /// The descriptors that came, in arrival order.
    pub fds: Vec<OwnedFd>,
}

impl FakeSentry {
    pub fn new(stream: UnixStream) -> FakeSentry {
        FakeSentry {
            stream,
            buffer: FrameBuffer::new(),
            fds: Vec::new(),
        }
    }

    /// The next whole request, or none once the agent closed the connection.
    pub fn request(&mut self) -> Option<(u32, Request)> {
        loop {
            if let Ok(Some(frame)) = self.buffer.next_frame() {
                let request = Request::decode(frame.kind, frame.payload).ok()?;
                return Some((frame.id, request));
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
            .ok()?;
            for message in control.drain() {
                if let RecvAncillaryMessage::ScmRights(fds) = message {
                    self.fds.extend(fds);
                }
            }
            if got.bytes == 0 {
                return None;
            }
            self.buffer.extend(&piece[..got.bytes]);
        }
    }

    /// Sends raw bytes.
    pub fn send(&mut self, bytes: &[u8]) {
        let _ = self.stream.write_all(bytes);
    }

    pub fn reply(&mut self, id: u32, reply: &Reply) {
        self.send(&reply.encode(id));
    }

    pub fn event(&mut self, event: &Event) {
        self.send(&event.encode());
    }

    /// Answers the first request, which must be `Hello`.
    pub fn hello(&mut self) {
        let Some((id, Request::Hello { version })) = self.request() else {
            panic!("the first request was no hello");
        };
        assert_eq!(version, VERSION);
        self.reply(id, &Reply::Hello { version: VERSION });
    }
}

/// A connected pair: the agent's end and the sentry's.
pub fn connected() -> (UnixStream, FakeSentry) {
    let (agent, sentry) = UnixStream::pair().unwrap_or_else(|error| panic!("pair: {error}"));
    (agent, FakeSentry::new(sentry))
}
