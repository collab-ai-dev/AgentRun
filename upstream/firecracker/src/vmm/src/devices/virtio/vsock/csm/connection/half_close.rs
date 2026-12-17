// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! A half-close of a connection reaches its other end, both ways.
//!
//! A guest that shuts down its send side (`VSOCK_OP_SHUTDOWN` with the SEND flag only) shuts
//! down the write side of the host stream once the TX buffer has drained into it: the host peer
//! reads the end of the stream and can still send. A host stream that reads its end without a
//! hang-up is the host peer's half-close: the guest gets a SEND-only shutdown and its writes
//! still reach the host, until the host hangs up or the guest shuts down its send side too.
//! Either side closing its send side after the other ends the connection.

use std::fmt::Debug;
use std::io;
use std::os::unix::io::AsRawFd;
use std::time::{Duration, Instant};

use vmm_sys_util::epoll::EventSet;

use super::{VsockConnection, VsockConnectionBackend};
use crate::devices::virtio::vsock::csm::{ConnState, PendingRx, defs};
use crate::devices::virtio::vsock::defs::uapi;
use crate::devices::virtio::vsock::packet::{VsockPacketHeader, VsockPacketTx};
use crate::logger::{debug, warn};

/// What a connection knows of the two halves of its host stream.
#[derive(Debug, Default)]
pub(super) struct HalfClose {
    /// The host stream hung up (EPOLLHUP): the end it reads is a full close.
    hung_up: bool,
    /// The write side of the host stream is shut down, after the guest shut down its send side.
    write_shut: bool,
}

impl HalfClose {
    /// Whether the host stream hung up.
    pub(super) fn hung_up(&self) -> bool {
        self.hung_up
    }

    /// The events a connection whose host stream shut down its write side waits for: the
    /// hang-up, until it comes. Not EPOLLIN, which the end of the stream would raise forever.
    pub(super) fn poll(&self, evset: &mut EventSet) {
        if !self.hung_up {
            evset.insert(EventSet::HANG_UP);
        }
    }
}

impl<S> VsockConnection<S>
where
    S: VsockConnectionBackend + Debug,
{
    /// Notes a hang-up of the host stream. A connection whose host stream shut down its write
    /// side reads no more, so the hang-up alone is due to reach the guest.
    pub(super) fn note_hang_up(&mut self, evset: EventSet) {
        if !evset.contains(EventSet::HANG_UP) {
            return;
        }
        self.half_close.hung_up = true;
        if self.state == ConnState::LocalHalfClosed {
            self.pending_rx.insert(PendingRx::Rw);
        }
    }

    /// Fills in the full shutdown that a hang-up after the host's half-close is due, and answers
    /// whether it did. A read the hang-up does not explain is dropped: the host sends no more.
    pub(super) fn host_hung_up_after_half_close(&mut self, hdr: &mut VsockPacketHeader) -> bool {
        if self.state != ConnState::LocalHalfClosed || !self.pending_rx.remove(PendingRx::Rw) {
            return false;
        }
        if !self.half_close.hung_up {
            return false;
        }
        self.state = ConnState::LocalClosed;
        self.expiry = Some(Instant::now() + Duration::from_millis(defs::CONN_SHUTDOWN_TIMEOUT_MS));
        hdr.set_op(uapi::VSOCK_OP_SHUTDOWN)
            .set_flag(uapi::VSOCK_FLAGS_SHUTDOWN_RCV)
            .set_flag(uapi::VSOCK_FLAGS_SHUTDOWN_SEND);
        self.last_fwd_cnt_to_peer = self.fwd_cnt;
        true
    }

    /// Fills in what the guest is told of the end of a host stream that did not hang up: the
    /// host peer shut down its write side. The guest may still send, unless it shut down its own
    /// send side already: then nothing flows either way, and the connection ends once the TX
    /// buffer has drained.
    pub(super) fn host_half_closed(&mut self, hdr: &mut VsockPacketHeader) {
        if let ConnState::PeerClosed(_, true) = self.state {
            self.state = ConnState::PeerClosed(true, true);
            if self.tx_buf.is_empty() {
                hdr.set_op(uapi::VSOCK_OP_RST);
            } else {
                self.expiry =
                    Some(Instant::now() + Duration::from_millis(defs::CONN_SHUTDOWN_TIMEOUT_MS));
                hdr.set_op(uapi::VSOCK_OP_SHUTDOWN)
                    .set_flag(uapi::VSOCK_FLAGS_SHUTDOWN_SEND);
            }
        } else {
            self.state = ConnState::LocalHalfClosed;
            hdr.set_op(uapi::VSOCK_OP_SHUTDOWN)
                .set_flag(uapi::VSOCK_FLAGS_SHUTDOWN_SEND);
        }
        self.last_fwd_cnt_to_peer = self.fwd_cnt;
    }

    /// Takes a guest packet once the host stream shut down its write side. The guest's data
    /// still reaches the host; its send-side shutdown ends the connection once the TX buffer has
    /// drained.
    pub(super) fn send_pkt_to_half_closed(&mut self, pkt: &VsockPacketTx) {
        match pkt.hdr.op() {
            uapi::VSOCK_OP_RW => {
                if pkt.buf_size() == 0 {
                    return;
                }
                if let Err(err) = self.send_bytes(pkt) {
                    warn!(
                        "vsock: error writing to local stream (lp={}, pp={}): {:?}",
                        self.local_port, self.peer_port, err
                    );
                    self.kill();
                    return;
                }
                if self.peer_needs_credit_update() {
                    self.pending_rx.insert(PendingRx::CreditUpdate);
                }
            }
            uapi::VSOCK_OP_SHUTDOWN if pkt.hdr.flags() & uapi::VSOCK_FLAGS_SHUTDOWN_SEND != 0 => {
                self.state = ConnState::PeerClosed(true, true);
                if self.tx_buf.is_empty() {
                    self.pending_rx.insert(PendingRx::Rst);
                } else {
                    self.expiry = Some(
                        Instant::now() + Duration::from_millis(defs::CONN_SHUTDOWN_TIMEOUT_MS),
                    );
                }
            }
            uapi::VSOCK_OP_CREDIT_REQUEST => self.pending_rx.insert(PendingRx::CreditUpdate),
            // A credit update was taken with the packet's header; a receive-only shutdown
            // changes nothing, the host sending no more.
            uapi::VSOCK_OP_CREDIT_UPDATE | uapi::VSOCK_OP_SHUTDOWN => {}
            _ => {
                debug!(
                    "vsock: dropping invalid TX pkt for a half-closed connection: pkt.hdr={:?}",
                    pkt.hdr
                );
            }
        }
    }

    /// Passes a guest's send-side shutdown to the host stream.
    pub(super) fn pass_guest_shutdown(&mut self, hdr: &VsockPacketHeader) {
        if hdr.op() == uapi::VSOCK_OP_SHUTDOWN {
            self.shut_host_write();
        }
    }

    /// Shuts down the write side of the host stream of a connection whose guest shut down its
    /// send side but still receives, once: the host peer reads the end of the stream. It waits
    /// while the TX buffer holds guest data, which the shutdown would cut off; the flush that
    /// drains the buffer calls it again.
    pub(super) fn shut_host_write(&mut self) {
        if self.state != ConnState::PeerClosed(false, true)
            || self.half_close.write_shut
            || self.half_close.hung_up
            || !self.tx_buf.is_empty()
        {
            return;
        }
        self.half_close.write_shut = true;
        // SAFETY: `shutdown` takes a descriptor the stream owns and touches no memory of the
        // process.
        if unsafe { libc::shutdown(self.stream.as_raw_fd(), libc::SHUT_WR) } != 0 {
            warn!(
                "vsock: error shutting down the write side of a local stream (lp={}, pp={}): {}",
                self.local_port,
                self.peer_port,
                io::Error::last_os_error()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{ErrorKind, Read, Write};
    use std::net::Shutdown;
    use std::num::Wrapping;
    use std::os::unix::net::UnixStream;

    use vmm_sys_util::epoll::EventSet;

    use super::super::VsockConnection;
    use crate::devices::virtio::vsock::csm::ConnState;
    use crate::devices::virtio::vsock::defs::uapi;
    use crate::devices::virtio::vsock::device::{RXQ_INDEX, TXQ_INDEX};
    use crate::devices::virtio::vsock::packet::{VsockPacketRx, VsockPacketTx};
    use crate::devices::virtio::vsock::test_utils::TestContext;
    use crate::devices::virtio::vsock::{VsockChannel, VsockEpollListener};

    const LOCAL_CID: u64 = 2;
    const PEER_CID: u64 = 3;
    const LOCAL_PORT: u32 = 1002;
    const PEER_PORT: u32 = 1003;
    const PEER_BUF_ALLOC: u32 = 64 * 1024;

    /// An established guest-initiated connection over one end of a socket pair; `host` is the
    /// other end, the host peer.
    struct Ctx {
        vsock: TestContext,
        // Two views of one packet in guest memory: the guest's TX and the guest's RX.
        rx_pkt: VsockPacketRx,
        tx_pkt: VsockPacketTx,
        conn: VsockConnection<UnixStream>,
        host: UnixStream,
    }

    impl Ctx {
        fn new() -> Self {
            let vsock = TestContext::new();
            let mut handler = vsock.create_event_handler_context();
            let mut rx_pkt = VsockPacketRx::new().unwrap();
            rx_pkt
                .parse(
                    &vsock.mem,
                    handler.device.queues[RXQ_INDEX].pop().unwrap().unwrap(),
                )
                .unwrap();
            let mut tx_pkt = VsockPacketTx::default();
            tx_pkt
                .parse(
                    &vsock.mem,
                    handler.device.queues[TXQ_INDEX].pop().unwrap().unwrap(),
                )
                .unwrap();
            let (stream, host) = UnixStream::pair().unwrap();
            stream.set_nonblocking(true).unwrap();
            host.set_nonblocking(true).unwrap();
            let mut conn = VsockConnection::new_peer_init(
                stream,
                LOCAL_CID,
                PEER_CID,
                LOCAL_PORT,
                PEER_PORT,
                PEER_BUF_ALLOC,
            );
            conn.recv_pkt(&vsock.mem, &mut rx_pkt).unwrap();
            assert_eq!(rx_pkt.hdr.op(), uapi::VSOCK_OP_RESPONSE);
            assert_eq!(conn.state, ConnState::Established);
            Self {
                vsock,
                rx_pkt,
                tx_pkt,
                conn,
                host,
            }
        }

        fn recv(&mut self) {
            self.conn
                .recv_pkt(&self.vsock.mem, &mut self.rx_pkt)
                .unwrap();
        }

        fn guest_packet(&mut self, op: u16, len: u32) {
            self.tx_pkt
                .hdr
                .set_src_cid(PEER_CID)
                .set_dst_cid(LOCAL_CID)
                .set_src_port(PEER_PORT)
                .set_dst_port(LOCAL_PORT)
                .set_type(uapi::VSOCK_TYPE_STREAM)
                .set_buf_alloc(PEER_BUF_ALLOC)
                .set_flags(0)
                .set_op(op)
                .set_len(len);
        }

        fn guest_sends(&mut self, op: u16) {
            self.guest_packet(op, 0);
            self.conn.send_pkt(&self.tx_pkt);
        }

        fn guest_shuts_down(&mut self, flags: u32) {
            self.guest_packet(uapi::VSOCK_OP_SHUTDOWN, 0);
            self.tx_pkt.hdr.set_flags(flags);
            self.conn.send_pkt(&self.tx_pkt);
        }

        fn guest_writes(&mut self, mut data: &[u8]) {
            let len = u32::try_from(data.len()).unwrap();
            self.guest_packet(uapi::VSOCK_OP_RW, len);
            self.rx_pkt
                .read_at_offset_from(&self.vsock.mem, &mut data, 0, len)
                .unwrap();
            self.conn.send_pkt(&self.tx_pkt);
        }

        /// The host peer shuts down its write side, and the connection reads its end.
        fn host_half_closes(&mut self) {
            self.host.shutdown(Shutdown::Write).unwrap();
            self.conn.notify(EventSet::IN);
            self.recv();
        }

        /// What the host peer reads now, and whether it read the end of the stream.
        fn host_reads(&mut self) -> (Vec<u8>, bool) {
            let mut read = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match self.host.read(&mut chunk) {
                    Ok(0) => return (read, true),
                    Ok(n) => read.extend_from_slice(&chunk[..n]),
                    Err(err) if err.kind() == ErrorKind::WouldBlock => return (read, false),
                    Err(err) => panic!("{err}"),
                }
            }
        }

        /// Fills the stream toward the host peer, so that the connection's writes would block.
        fn fill_toward_host(&mut self) {
            let chunk = [0u8; 4096];
            loop {
                match self.conn.stream.write(&chunk) {
                    Ok(_) => {}
                    Err(err) if err.kind() == ErrorKind::WouldBlock => return,
                    Err(err) => panic!("{err}"),
                }
            }
        }

        fn shutdown_flags(&self) -> (bool, bool) {
            let flags = self.rx_pkt.hdr.flags();
            (
                flags & uapi::VSOCK_FLAGS_SHUTDOWN_RCV != 0,
                flags & uapi::VSOCK_FLAGS_SHUTDOWN_SEND != 0,
            )
        }
    }

    #[test]
    fn a_guest_send_shutdown_reaches_the_host_at_once_and_the_host_still_sends() {
        let mut ctx = Ctx::new();
        ctx.guest_shuts_down(uapi::VSOCK_FLAGS_SHUTDOWN_SEND);
        assert_eq!(ctx.conn.state, ConnState::PeerClosed(false, true));
        assert!(ctx.conn.half_close.write_shut);
        assert_eq!(ctx.host_reads(), (Vec::new(), true));

        ctx.host.write_all(&[1, 2, 3]).unwrap();
        ctx.conn.notify(EventSet::IN);
        ctx.recv();
        assert_eq!(ctx.rx_pkt.hdr.op(), uapi::VSOCK_OP_RW);
        assert_eq!(ctx.rx_pkt.hdr.len(), 3);
    }

    #[test]
    fn peer_send_shutdown_defers_host_write_until_drained() {
        let mut ctx = Ctx::new();
        ctx.fill_toward_host();
        ctx.guest_writes(&[1, 2, 3, 4]);
        assert!(!ctx.conn.tx_buf.is_empty());

        ctx.guest_shuts_down(uapi::VSOCK_FLAGS_SHUTDOWN_SEND);
        assert_eq!(ctx.conn.state, ConnState::PeerClosed(false, true));
        assert!(!ctx.conn.half_close.write_shut);
        let (filled, end) = ctx.host_reads();
        assert!(!filled.is_empty());
        assert!(!end);

        ctx.conn.notify(EventSet::OUT);
        assert!(ctx.conn.tx_buf.is_empty());
        assert!(ctx.conn.half_close.write_shut);
        assert_eq!(ctx.host_reads(), (vec![1, 2, 3, 4], true));
    }

    #[test]
    fn local_read_eof_sends_half_shutdown() {
        let mut ctx = Ctx::new();
        ctx.host_half_closes();
        assert_eq!(ctx.rx_pkt.hdr.op(), uapi::VSOCK_OP_SHUTDOWN);
        assert_eq!(ctx.shutdown_flags(), (false, true));
        assert_eq!(ctx.conn.state, ConnState::LocalHalfClosed);
        assert!(!ctx.conn.will_expire());
        assert!(!ctx.conn.has_pending_rx());

        let evset = ctx.conn.get_polled_evset();
        assert!(evset.contains(EventSet::HANG_UP));
        assert!(!evset.contains(EventSet::IN));
    }

    #[test]
    fn local_read_eof_preserves_guest_to_host_writes() {
        let mut ctx = Ctx::new();
        ctx.host_half_closes();
        assert_eq!(ctx.conn.state, ConnState::LocalHalfClosed);

        ctx.guest_writes(&[5, 6, 7, 8]);
        assert_eq!(ctx.host_reads(), (vec![5, 6, 7, 8], false));

        ctx.guest_sends(uapi::VSOCK_OP_CREDIT_REQUEST);
        ctx.recv();
        assert_eq!(ctx.rx_pkt.hdr.op(), uapi::VSOCK_OP_CREDIT_UPDATE);
        assert_eq!(ctx.conn.state, ConnState::LocalHalfClosed);
    }

    #[test]
    fn local_half_close_then_hup_sends_full_shutdown() {
        let mut ctx = Ctx::new();
        ctx.host_half_closes();
        assert_eq!(ctx.conn.state, ConnState::LocalHalfClosed);

        // The guest has no buffer space left: the full shutdown does not wait for credit.
        ctx.conn.peer_fwd_cnt = Wrapping(0);
        ctx.conn.rx_cnt = Wrapping(PEER_BUF_ALLOC);
        ctx.conn.notify(EventSet::HANG_UP);
        assert!(ctx.conn.has_pending_rx());
        assert!(ctx.conn.get_polled_evset().is_empty());

        ctx.recv();
        assert_eq!(ctx.rx_pkt.hdr.op(), uapi::VSOCK_OP_SHUTDOWN);
        assert_eq!(ctx.shutdown_flags(), (true, true));
        assert_eq!(ctx.conn.state, ConnState::LocalClosed);
        assert!(ctx.conn.will_expire());
    }

    #[test]
    fn local_read_eof_then_peer_send_shutdown_terminates() {
        let mut ctx = Ctx::new();
        ctx.host_half_closes();
        assert_eq!(ctx.conn.state, ConnState::LocalHalfClosed);

        ctx.guest_shuts_down(uapi::VSOCK_FLAGS_SHUTDOWN_SEND);
        assert_eq!(ctx.conn.state, ConnState::PeerClosed(true, true));
        assert!(ctx.conn.has_pending_rx());

        // The guest's send side is shut down: its data no longer reaches the host.
        ctx.guest_writes(&[1, 2, 3, 4]);
        assert_eq!(ctx.host_reads(), (Vec::new(), false));

        ctx.recv();
        assert_eq!(ctx.rx_pkt.hdr.op(), uapi::VSOCK_OP_RST);
    }

    #[test]
    fn local_half_close_then_peer_send_shutdown_drains_then_terminates() {
        let mut ctx = Ctx::new();
        ctx.host_half_closes();
        ctx.fill_toward_host();
        ctx.guest_writes(&[1, 2, 3, 4]);
        assert!(!ctx.conn.tx_buf.is_empty());
        assert!(ctx.conn.get_polled_evset().contains(EventSet::OUT));

        ctx.guest_shuts_down(uapi::VSOCK_FLAGS_SHUTDOWN_SEND);
        assert_eq!(ctx.conn.state, ConnState::PeerClosed(true, true));
        assert!(!ctx.conn.has_pending_rx());
        assert!(ctx.conn.will_expire());

        let _filled = ctx.host_reads();
        ctx.conn.notify(EventSet::OUT);
        assert!(ctx.conn.tx_buf.is_empty());
        assert!(ctx.conn.has_pending_rx());
        ctx.recv();
        assert_eq!(ctx.rx_pkt.hdr.op(), uapi::VSOCK_OP_RST);
        let (data, _) = ctx.host_reads();
        assert_eq!(data, [1, 2, 3, 4]);
    }

    #[test]
    fn peer_send_shutdown_then_local_read_eof_terminates() {
        let mut ctx = Ctx::new();
        ctx.guest_shuts_down(uapi::VSOCK_FLAGS_SHUTDOWN_SEND);
        assert_eq!(ctx.conn.state, ConnState::PeerClosed(false, true));

        ctx.host_half_closes();
        assert_eq!(ctx.rx_pkt.hdr.op(), uapi::VSOCK_OP_RST);
        assert_eq!(ctx.conn.state, ConnState::PeerClosed(true, true));
    }

    #[test]
    fn a_host_hang_up_with_its_data_read_is_a_full_close_as_before() {
        let mut ctx = Ctx::new();
        ctx.host.write_all(&[9]).unwrap();
        ctx.conn.notify(EventSet::IN | EventSet::HANG_UP);
        ctx.recv();
        assert_eq!(ctx.rx_pkt.hdr.op(), uapi::VSOCK_OP_RW);

        ctx.host.shutdown(Shutdown::Both).unwrap();
        ctx.recv();
        assert_eq!(ctx.rx_pkt.hdr.op(), uapi::VSOCK_OP_SHUTDOWN);
        assert_eq!(ctx.shutdown_flags(), (true, true));
        assert_eq!(ctx.conn.state, ConnState::LocalClosed);
    }
}
