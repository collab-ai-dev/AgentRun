// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! RX buffers chained to more descriptors, as macOS's driver posts them:
//! the packet uses the first buffer after the header only, and is sized to
//! it.

use virtio_bindings::virtio_ring::{VRING_DESC_F_NEXT, VRING_DESC_F_WRITE};
use virtio_queue::QueueT;
use vm_memory::{Bytes, GuestAddress};
use vm_virtio::queue::testing::VirtQueue as GuestQ;

use super::{VSOCK_PKT_HDR_SIZE, VsockPacket};
use crate::GuestMemory;
use crate::vsock::VsockError;

const HDR: u64 = 0x0040_0000;
const BUF: u64 = 0x0040_1000;
const MORE: u64 = 0x0040_3000;

fn rx_queue<'a>(mem: &'a GuestMemory, descriptors: &[(u64, u32, u16)]) -> GuestQ<'a, GuestMemory> {
    let queue = GuestQ::new(GuestAddress(0x0010_0000), mem, 4);
    for (i, (addr, len, flags)) in descriptors.iter().enumerate() {
        let next = if flags & VRING_DESC_F_NEXT as u16 == 0 {
            0
        } else {
            i as u16 + 1
        };
        queue.dtable[i].set(*addr, *len, *flags, next);
    }
    queue.avail.ring[0].set(0);
    queue.avail.idx.set(1);
    queue
}

fn assemble(mem: &GuestMemory, descriptors: &[(u64, u32, u16)]) -> Result<VsockPacket, VsockError> {
    let guest = rx_queue(mem, descriptors);
    let mut queue = guest.create_queue();
    let mut chain = queue.pop_descriptor_chain(mem).unwrap();
    VsockPacket::from_rx_virtq_head(&mut chain, None)
}

fn memory() -> GuestMemory {
    GuestMemory::from_ranges(&[(GuestAddress(0), 64 << 20)]).unwrap()
}

#[test]
fn a_buffer_chained_to_more_is_accepted_and_only_it_is_used() {
    let mem = memory();
    let write = VRING_DESC_F_WRITE as u16;
    let chained = (VRING_DESC_F_WRITE | VRING_DESC_F_NEXT) as u16;
    let mut pkt = assemble(
        &mem,
        &[
            (HDR, VSOCK_PKT_HDR_SIZE as u32, chained),
            (BUF, 2048, chained),
            (MORE, 4096, write),
        ],
    )
    .unwrap();
    assert_eq!(pkt.buf_capacity(), Some(2048));

    // A packet fills the first buffer, and no byte reaches the next one.
    pkt.copy_buf_from_slice(0, &[0x5a; 2048]).unwrap();
    pkt.copy_buf_from_slice(2047, &[0x5a; 2]).unwrap_err();
    let mut next = [0u8; 16];
    mem.read_slice(&mut next, GuestAddress(MORE)).unwrap();
    assert_eq!(next, [0; 16]);
    pkt.set_len(2048);
    pkt.commit_hdr(&mem).unwrap();
    pkt.set_len(2049);
    pkt.commit_hdr(&mem).unwrap_err();
}

#[test]
fn the_two_descriptor_and_one_descriptor_forms_are_unchanged() {
    let mem = memory();
    let write = VRING_DESC_F_WRITE as u16;
    let chained = (VRING_DESC_F_WRITE | VRING_DESC_F_NEXT) as u16;
    let pkt = assemble(
        &mem,
        &[
            (HDR, VSOCK_PKT_HDR_SIZE as u32, chained),
            (BUF, 4096, write),
        ],
    )
    .unwrap();
    assert_eq!(pkt.buf_capacity(), Some(4096));

    let pkt = assemble(&mem, &[(HDR, VSOCK_PKT_HDR_SIZE as u32 + 1024, write)]).unwrap();
    assert_eq!(pkt.buf_capacity(), Some(1024));
}
