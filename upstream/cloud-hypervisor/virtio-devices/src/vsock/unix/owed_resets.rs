// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The resets that a restored guest is owed: one for each connection its
//! snapshot names, all of which ended with the VM that was saved. The RX queue
//! has places for a part of them. The rest wait here and follow as the guest
//! takes the first, so that no guest process reads for ever from a peer that is
//! gone.

use super::muxer::MuxerRx;
use super::muxer_rxq::MuxerRxQ;

/// The connections whose reset is not queued yet, as (local port, peer port).
#[derive(Debug, Default)]
pub(super) struct OwedResets(Vec<(u32, u32)>);

impl OwedResets {
    /// Owes a reset to each of `connections`.
    pub(super) fn owe(&mut self, connections: Vec<(u32, u32)>) {
        self.0.extend(connections);
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Queues as many as `rxq` has places for.
    pub(super) fn refill(&mut self, rxq: &mut MuxerRxQ) {
        while !rxq.is_full()
            && let Some((local_port, peer_port)) = self.0.pop()
        {
            if !rxq.push(MuxerRx::RstPkt {
                local_port,
                peer_port,
            }) {
                self.0.push((local_port, peer_port));
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use virtio_queue::QueueOwnedT;

    use super::super::super::packet::VsockPacket;
    use super::super::super::tests::TestContext;
    use super::super::super::{VsockBackend, VsockChannel, VsockError};
    use super::super::{VsockUnixBackend, defs};

    /// A guest that was saved with as many connections as a device carries
    /// hears of the end of each, once.
    #[test]
    fn test_every_saved_connection_is_reset_once() {
        let ctx = TestContext::new();
        let mut handler = ctx.create_epoll_handler_context();
        let mut pkt = VsockPacket::from_rx_virtq_head(
            &mut handler.handler.queues[0]
                .iter(&ctx.mem)
                .unwrap()
                .next()
                .unwrap(),
            None,
        )
        .unwrap();
        let dir = vmm_sys_util::tempdir::TempDir::new().unwrap();
        let path = dir.as_path().join("v.sock");
        let mut muxer = VsockUnixBackend::new(3, path.to_str().unwrap().to_string()).unwrap();
        assert!(!muxer.has_pending_rx());

        let saved: Vec<(u32, u32)> = (0..defs::MAX_CONNECTIONS as u32)
            .map(|at| ((1 << 30) + at, 1024 + at % 3))
            .collect();
        muxer.queue_rst_for_connections(saved.clone());
        let mut reset = HashSet::new();
        for taken in 0..saved.len() {
            assert!(muxer.has_pending_rx(), "after {taken}");
            muxer.recv_pkt(&mut pkt).unwrap();
            assert_eq!(pkt.op(), super::super::super::defs::uapi::VSOCK_OP_RST);
            assert!(reset.insert((pkt.src_port(), pkt.dst_port())));
        }
        assert_eq!(reset, saved.into_iter().collect());
        assert!(!muxer.has_pending_rx());
        assert!(matches!(muxer.recv_pkt(&mut pkt), Err(VsockError::NoData)));
    }
}
