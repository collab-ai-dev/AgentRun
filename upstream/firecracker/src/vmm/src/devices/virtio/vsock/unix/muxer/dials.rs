// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The host's streams until each has named a port, and what ends a connection the loop does not
//! watch.
//!
//! - A stream that has named no port is counted with the connections, and of those that say nothing
//!   the oldest gives way: the descriptors of a VMM stay below its limit whatever its host does.
//!   Its line may come in pieces.
//! - An accept that fails for want of a descriptor or of memory leaves its connection in the
//!   backlog, which would raise the same event without end. The host socket is left alone until a
//!   descriptor was closed, or for a second.
//! - A descriptor the loop refuses would hold a connection that hears nothing again: it ends.
//! - The timeouts of connections are looked at when a turn of the loop had work for the device:
//!   they are lower bounds, and an idle VMM does not wake for them.

use std::io::{ErrorKind, Read};
use std::os::unix::io::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use utils::time::TimerFd;

use super::{ConnMapKey, EpollListener, VsockMuxer};
use crate::devices::virtio::vsock::VsockChannel;
use crate::devices::virtio::vsock::defs::uapi;
use crate::devices::virtio::vsock::metrics::METRICS;
use crate::devices::virtio::vsock::unix::{MuxerConnection, VsockUnixBackendError, defs};
use crate::logger::{IncMetric, error, info, warn};

/// The most streams that have named no port.
const SILENT: usize = 64;
/// How long a host socket that could not accept is left alone where nothing is closed before.
const ACCEPT_AGAIN: Duration = Duration::from_secs(1);
/// The most bytes of the line that names a port.
const LINE: usize = 32;
/// The bytes of the shortest line, `connect 0`: no more of one are read at once, since what follows
/// a line is the guest's.
const SHORTEST_LINE: usize = 10;

/// A stream that has not named its port.
#[derive(Debug)]
struct Dial {
    fd: RawFd,
    line: [u8; LINE],
    read: usize,
}

impl Dial {
    /// Reads on in the line, and answers whether it is whole.
    fn read_line(&mut self, stream: &mut impl Read) -> std::io::Result<bool> {
        loop {
            let more = SHORTEST_LINE.saturating_sub(self.read).max(1);
            match stream.read(&mut self.line[self.read..self.read + more]) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(read) => self.read += read,
                Err(err) if err.kind() == ErrorKind::WouldBlock => return Ok(false),
                Err(err) if err.kind() == ErrorKind::Interrupted => {}
                Err(err) => return Err(err),
            }
            if self.line[self.read - 1] == b'\n' || self.read == LINE {
                return Ok(true);
            }
        }
    }
}

/// The streams that have named no port, and the state of the host socket.
#[derive(Debug)]
pub(super) struct Dials {
    /// In the order in which they came.
    silent: Vec<Dial>,
    /// The host socket is not watched: its last accept failed.
    blocked: bool,
    timer: TimerFd,
}

impl Dials {
    pub(super) fn new() -> Dials {
        Dials {
            silent: Vec::new(),
            blocked: false,
            timer: TimerFd::new(),
        }
    }

    /// After every listener is gone.
    pub(super) fn reset(&mut self) {
        self.silent.clear();
        self.blocked = false;
    }
}

impl VsockMuxer {
    /// Has the loop watch the timer of a failed accept.
    pub(super) fn watch_accept_timer(&mut self) {
        let fd = self.dials.timer.as_raw_fd();
        if !self.listener_map.contains_key(&fd)
            && let Err(err) = self.add_listener(fd, EpollListener::AcceptTimer)
        {
            error!("vsock: cannot watch the timer of the host socket: {err:?}");
        }
    }

    /// Removes the listener on `fd`; the stream it owns is closed once the loop forgot it.
    pub(super) fn retire_listener(&mut self, fd: RawFd) {
        if let Some(EpollListener::LocalStream(stream)) = self.remove_listener(fd) {
            self.epoll.retire(stream);
        }
    }

    /// Accepts a stream of the host, which names its port next.
    pub(super) fn accept_dial(&mut self) {
        let stream = match self.host_sock.accept() {
            Ok((stream, _)) => stream,
            Err(err) => {
                // Nobody waits any more, or a signal came.
                if !matches!(
                    err.kind(),
                    ErrorKind::WouldBlock | ErrorKind::Interrupted | ErrorKind::ConnectionAborted
                ) {
                    warn!("vsock: cannot accept a host connection now: {err}");
                    self.block_accept();
                }
                return;
            }
        };
        if self.conn_map.len() + self.dials.silent.len() >= defs::MAX_CONNECTIONS {
            warn!("vsock: connection limit reached; refusing new host connection");
            return;
        }
        if let Err(err) = stream.set_nonblocking(true) {
            warn!("vsock: cannot use a host connection: {err}");
            return;
        }
        if self.dials.silent.len() >= SILENT {
            let oldest = self.dials.silent.remove(0);
            info!("vsock: a host connection that named no port gives way");
            self.retire_listener(oldest.fd);
        }
        let fd = stream.as_raw_fd();
        match self.add_listener(fd, EpollListener::LocalStream(stream)) {
            Ok(()) => self.dials.silent.push(Dial {
                fd,
                line: [0; LINE],
                read: 0,
            }),
            Err(err) => warn!("vsock: unable to accept local connection: {err:?}"),
        }
    }

    /// Leaves the host socket alone until a descriptor is closed, or the timer fires.
    fn block_accept(&mut self) {
        self.remove_listener(self.host_sock.as_raw_fd());
        self.dials.blocked = true;
        self.watch_accept_timer();
        self.dials.timer.arm(ACCEPT_AGAIN, None);
    }

    /// Watches the host socket again where a failed accept ended that.
    pub(super) fn accept_again(&mut self) {
        if !std::mem::take(&mut self.dials.blocked) {
            return;
        }
        let fd = self.host_sock.as_raw_fd();
        if let Err(err) = self.add_listener(fd, EpollListener::HostSock) {
            error!("vsock: cannot watch the host socket: {err:?}");
        }
    }

    pub(super) fn accept_timer_fired(&mut self) {
        self.dials.timer.read();
        self.accept_again();
    }

    /// Reads the port that the stream `fd` names, once its line is whole, and asks the guest for a
    /// connection to it.
    pub(super) fn read_dial(&mut self, fd: RawFd) {
        let Some(at) = self.dials.silent.iter().position(|dial| dial.fd == fd) else {
            return;
        };
        let Some(EpollListener::LocalStream(stream)) = self.listener_map.get_mut(&fd) else {
            return;
        };
        let dial = &mut self.dials.silent[at];
        let port = match dial.read_line(stream) {
            Ok(false) => return,
            Ok(true) => Self::read_local_stream_port(&mut &dial.line[..dial.read]),
            Err(err) => Err(VsockUnixBackendError::UnixRead(err)),
        };
        self.dials.silent.remove(at);
        let Some(EpollListener::LocalStream(stream)) = self.remove_listener(fd) else {
            return;
        };
        let added = match port {
            Ok(peer_port) => self.dial_guest(stream, peer_port),
            Err(err) => {
                self.epoll.retire(stream);
                Err(err)
            }
        };
        if let Err(err) = added {
            info!("vsock: error adding local-init connection: {err:?}");
        }
    }

    fn dial_guest(
        &mut self,
        stream: UnixStream,
        peer_port: u32,
    ) -> Result<(), VsockUnixBackendError> {
        let local_port = self.allocate_local_port();
        let conn = MuxerConnection::new_local_init(
            stream,
            uapi::VSOCK_HOST_CID,
            self.cid,
            local_port,
            peer_port,
        );
        let key = ConnMapKey {
            local_port,
            peer_port,
        };
        self.add_connection(key, conn)
            .inspect_err(|_| self.free_local_port(local_port))
    }

    /// Ends what the descriptor `fd`, which the loop does not watch, belongs to.
    pub(super) fn end_unwatched(&mut self, fd: RawFd) {
        METRICS.muxer_event_fails.inc();
        self.epoll.forget(fd);
        match self.listener_map.remove(&fd) {
            Some(EpollListener::Connection { key, .. }) => self.kill_connection(key),
            Some(EpollListener::LocalStream(stream)) => {
                self.dials.silent.retain(|dial| dial.fd != fd);
                self.epoll.retire(stream);
            }
            Some(EpollListener::HostSock) => self.block_accept(),
            Some(EpollListener::AcceptTimer) | None => {}
        }
    }

    /// Ends the connections past their timeout, and answers whether the guest is to hear of one.
    pub(super) fn end_expired(&mut self) -> bool {
        if self.killq.is_empty() && self.killq.is_synced() {
            return false;
        }
        self.sweep_killq();
        self.has_pending_rx()
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use vm_memory::{Bytes, GuestAddress};
    use vmm_sys_util::epoll::EventSet;
    use vmm_sys_util::tempdir::TempDir;

    use super::*;
    use crate::devices::virtio::device::VirtioDevice;
    use crate::devices::virtio::vsock::csm::ConnState;
    use crate::devices::virtio::vsock::packet::VsockPacketTx;
    use crate::devices::virtio::vsock::test_utils::{EventHandlerContext, TestContext};
    use crate::devices::virtio::vsock::unix::FakeLoop;
    use crate::devices::virtio::vsock::{Vsock, VsockUnixBackend};

    const GUEST_CID: u64 = 52;
    const AGENT: u32 = 1024;
    /// Where the guest's only receive buffer is, and the operation in its header.
    const RX_OP: GuestAddress = GuestAddress(0x0040_0000 + 30);

    /// An activated device over a host socket, in a loop of the test.
    struct Host<'a> {
        device: Vsock<VsockUnixBackend>,
        guest: EventHandlerContext<'a>,
        poller: FakeLoop,
        dir: TempDir,
    }

    impl<'a> Host<'a> {
        fn new(ctx: &'a TestContext) -> Host<'a> {
            let dir = TempDir::new().unwrap();
            let path = dir.as_path().join("v.sock");
            let path = path.to_str().unwrap().to_string();
            let backend = VsockUnixBackend::new(GUEST_CID, path).unwrap();
            let guest = ctx.create_event_handler_context();
            let queues = vec![
                guest.guest_rxvq.create_queue(),
                guest.guest_txvq.create_queue(),
                guest.guest_evvq.create_queue(),
            ];
            // The guest sent nothing.
            guest.guest_txvq.avail.idx.set(0);
            let mut device = Vsock::with_queues(GUEST_CID, backend, queues).unwrap();
            device
                .activate(ctx.mem.clone(), ctx.interrupt.clone())
                .unwrap();
            let mut host = Host {
                device,
                guest,
                poller: FakeLoop::default(),
                dir,
            };
            host.end_turn();
            host
        }

        fn end_turn(&mut self) {
            self.device.end_turn_of(&mut self.poller);
        }

        fn muxer(&mut self) -> &mut VsockMuxer {
            &mut self.device.backend
        }

        fn dial(&self) -> UnixStream {
            let stream = UnixStream::connect(self.dir.as_path().join("v.sock")).unwrap();
            stream.set_nonblocking(true).unwrap();
            stream
        }

        /// The host socket is readable.
        fn accept(&mut self) {
            let fd = self.muxer().host_sock.as_raw_fd();
            self.device.notify_backend_fd(fd, EventSet::IN);
        }

        /// The stream that came last is readable.
        fn read_last(&mut self) {
            let fd = self.muxer().dials.silent.last().unwrap().fd;
            self.device.notify_backend_fd(fd, EventSet::IN);
        }

        /// The guest gives its receive buffer once more.
        fn give_buffer(&mut self) {
            let next = self.guest.guest_rxvq.avail.idx.get();
            self.guest.guest_rxvq.avail.ring[usize::from(next)].set(0);
            self.guest.guest_rxvq.avail.idx.set(next + 1);
        }

        /// The guest takes the connection that it was asked for last.
        fn take(&mut self) -> ConnMapKey {
            let key = ConnMapKey {
                local_port: self.muxer().local_port_last,
                peer_port: AGENT,
            };
            let mut packet = VsockPacketTx::default();
            packet
                .hdr
                .set_type(uapi::VSOCK_TYPE_STREAM)
                .set_op(uapi::VSOCK_OP_RESPONSE)
                .set_src_cid(GUEST_CID)
                .set_dst_cid(uapi::VSOCK_HOST_CID)
                .set_src_port(key.peer_port)
                .set_dst_port(key.local_port)
                .set_buf_alloc(64 * 1024);
            self.muxer().send_pkt(&packet);
            key
        }
    }

    fn read(stream: &mut UnixStream) -> std::io::Result<Vec<u8>> {
        let mut buf = [0u8; 64];
        stream.read(&mut buf).map(|read| buf[..read].to_vec())
    }

    fn nothing_yet(stream: &mut UnixStream) {
        assert_eq!(read(stream).unwrap_err().kind(), ErrorKind::WouldBlock);
    }

    fn op(ctx: &TestContext) -> u16 {
        ctx.mem.read_obj(RX_OP).unwrap()
    }

    #[test]
    fn test_a_connection_the_loop_refuses_ends_in_the_same_turn() {
        let ctx = TestContext::new();
        let mut host = Host::new(&ctx);
        let mut client = host.dial();
        host.accept();
        host.end_turn();
        client.write_all(b"CONNECT 1024\n").unwrap();
        host.read_last();
        host.end_turn();
        assert_eq!(op(&ctx), uapi::VSOCK_OP_REQUEST);
        host.give_buffer();
        let key = host.take();
        assert_eq!(host.muxer().conn_map[&key].state(), ConnState::Established);
        let fails = METRICS.muxer_event_fails.count();
        host.poller.refuse = 1;
        host.end_turn();

        assert_eq!(op(&ctx), uapi::VSOCK_OP_RST);
        assert!(host.muxer().conn_map.is_empty());
        assert_eq!(METRICS.muxer_event_fails.count(), fails + 1);
        let said = read(&mut client).unwrap();
        assert_eq!(said, format!("OK {}\n", key.local_port).as_bytes());
        assert_eq!(read(&mut client).unwrap(), b"", "the end of the stream");

        // The next stream, which may have the same number, is watched.
        let mut next = host.dial();
        host.accept();
        host.end_turn();
        next.write_all(b"CONNECT 1024\n").unwrap();
        host.read_last();
        assert_eq!(host.muxer().conn_map.len(), 1);
    }

    #[test]
    fn test_a_silent_stream_the_loop_refuses_reads_its_end() {
        let ctx = TestContext::new();
        let mut host = Host::new(&ctx);
        let mut client = host.dial();
        host.accept();
        host.poller.refuse = 1;
        host.end_turn();
        assert_eq!(read(&mut client).unwrap(), b"");
        assert!(host.muxer().dials.silent.is_empty());
    }

    /// The loop's refusal of the host socket, like an accept that found no descriptor, leaves the
    /// guest unreachable for a second and no longer.
    #[test]
    fn test_a_host_socket_that_is_not_watched_is_tried_again() {
        let ctx = TestContext::new();
        let mut host = Host::new(&ctx);
        host.muxer().block_accept();
        host.end_turn();
        let fd = host.muxer().host_sock.as_raw_fd();
        assert_eq!(host.muxer().epoll.wanted(fd), None);
        std::thread::sleep(ACCEPT_AGAIN + Duration::from_millis(50));
        host.poller.refuse = 1;
        let timer = host.muxer().dials.timer.as_raw_fd();
        host.device.notify_backend_fd(timer, EventSet::IN);
        host.end_turn();
        assert_eq!(host.muxer().epoll.wanted(fd), None, "refused");
        assert!(host.muxer().dials.timer.is_armed());

        // A descriptor that is closed is one the socket can use at once.
        let (ours, _theirs) = UnixStream::pair().unwrap();
        host.muxer().epoll.retire(ours);
        host.end_turn();
        assert_eq!(host.muxer().epoll.wanted(fd), Some(EventSet::IN));
        let mut client = host.dial();
        host.accept();
        nothing_yet(&mut client);
        assert_eq!(host.muxer().dials.silent.len(), 1);
    }

    #[test]
    fn test_a_line_in_pieces_names_its_port() {
        let ctx = TestContext::new();
        let mut host = Host::new(&ctx);
        let mut client = host.dial();
        host.accept();
        host.read_last();
        for piece in ["CONN", "ECT 10", "24", "\n"] {
            assert!(host.muxer().conn_map.is_empty());
            client.write_all(piece.as_bytes()).unwrap();
            host.read_last();
            host.end_turn();
        }
        let key = host.take();
        host.end_turn();
        let said = read(&mut client).unwrap();
        assert_eq!(said, format!("OK {}\n", key.local_port).as_bytes());

        let mut wrong = host.dial();
        host.accept();
        wrong.write_all(b"CONNECT nowhere\n").unwrap();
        host.read_last();
        host.end_turn();
        assert_eq!(read(&mut wrong).unwrap(), b"");
    }

    #[test]
    fn test_of_too_many_silent_streams_the_oldest_gives_way() {
        let ctx = TestContext::new();
        let mut host = Host::new(&ctx);
        let mut clients: Vec<UnixStream> = (0..SILENT)
            .map(|_| {
                let client = host.dial();
                host.accept();
                client
            })
            .collect();
        host.end_turn();
        nothing_yet(&mut clients[0]);
        clients.push(host.dial());
        host.accept();
        host.end_turn();
        assert_eq!(read(&mut clients[0]).unwrap(), b"");
        nothing_yet(&mut clients[1]);
        clients[SILENT].write_all(b"CONNECT 1024\n").unwrap();
        host.read_last();
        assert_eq!(host.muxer().conn_map.len(), 1);
    }

    /// A stream that ends within a turn keeps its number for the turn: an event that the loop
    /// reported of it does not reach the stream that was accepted after.
    #[test]
    fn test_a_number_changes_its_owner_between_turns_alone() {
        let ctx = TestContext::new();
        let mut host = Host::new(&ctx);
        let mut client = host.dial();
        host.accept();
        host.end_turn();
        client.write_all(b"CONNECT 1024\n").unwrap();
        let first = host.muxer().dials.silent[0].fd;
        host.read_last();
        let key = host.take();
        host.end_turn();
        host.muxer().remove_connection(key);
        let _next = host.dial();
        host.accept();
        assert_ne!(host.muxer().dials.silent[0].fd, first);
        host.device
            .notify_backend_fd(first, EventSet::IN | EventSet::HANG_UP);
        assert_eq!(host.muxer().dials.silent.len(), 1);
    }

    #[test]
    fn test_a_turn_ends_what_is_past_its_time() {
        let ctx = TestContext::new();
        let mut host = Host::new(&ctx);
        let mut client = host.dial();
        host.accept();
        client.write_all(b"CONNECT 1024\n").unwrap();
        host.read_last();
        host.end_turn();
        assert_eq!(op(&ctx), uapi::VSOCK_OP_REQUEST);
        host.give_buffer();
        // The guest does not answer. A turn with any work of the device ends the connection.
        std::thread::sleep(Duration::from_millis(2_050));
        host.end_turn();
        assert_eq!(op(&ctx), uapi::VSOCK_OP_RST);
        assert!(host.muxer().conn_map.is_empty());
        assert_eq!(read(&mut client).unwrap(), b"");
    }
}
