// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A read writes guest memory behind the dirty bitmap: the kernel or the
//! engine fills the buffers through their host addresses. The device marks a
//! read's buffers dirty itself, when it admits the read, so that a harvest of
//! the bitmap while the read runs still finds its pages, and again when the
//! read completes, whether it succeeded or not, since a failed read may have
//! written part of its buffers.

use block::{Request, RequestType};
use log::warn;
use vm_memory::GuestMemoryBackend;
use vm_memory::bitmap::Bitmap;

use crate::GuestMemory;

/// Marks the buffers of a read dirty; any other request writes no guest
/// memory but its status.
pub(super) fn mark(mem: &GuestMemory, request: &Request) {
    if request.request_type() != RequestType::In {
        return;
    }
    for &(addr, len) in request.data_descriptors() {
        if len == 0 {
            continue;
        }
        match mem.get_slice(addr, len as usize) {
            Ok(slice) => slice.bitmap().mark_dirty(0, len as usize),
            Err(e) => warn!("Cannot mark a read's buffer dirty: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use virtio_bindings::virtio_blk::VIRTIO_BLK_T_IN;
    use virtio_bindings::virtio_ring::{VRING_DESC_F_NEXT, VRING_DESC_F_WRITE};
    use virtio_queue::QueueOwnedT;
    use vm_memory::{Bytes, GuestAddress, GuestAddressSpace, GuestMemoryAtomic};
    use vm_virtio::queue::testing::VirtQueue as GuestQ;

    use super::*;

    #[test]
    fn a_read_marks_its_buffers_and_nothing_else() {
        let mem = GuestMemoryAtomic::new(
            GuestMemory::from_ranges(&[(GuestAddress(0), 0x40000)]).unwrap(),
        );
        let guard = mem.memory();
        let vq = GuestQ::new(GuestAddress(0x1000), &*guard, 4);
        guard
            .write_obj(VIRTIO_BLK_T_IN, GuestAddress(0x2000))
            .unwrap();
        let next = VRING_DESC_F_NEXT as u16;
        let write = VRING_DESC_F_WRITE as u16;
        vq.dtable[0].set(0x2000, 16, next, 1);
        vq.dtable[1].set(0x10000, 0x2000, next | write, 2);
        vq.dtable[2].set(0x4000, 1, write, 0);
        vq.avail.ring[0].set(0);
        vq.avail.idx.set(1);
        let mut queue = vq.create_queue();
        let mut chain = queue.iter(mem.memory()).unwrap().next().unwrap();
        let request = Request::parse(&mut chain, None).unwrap();

        let dirty = |addr: u64| {
            guard
                .get_slice(GuestAddress(addr), 1)
                .unwrap()
                .bitmap()
                .dirty_at(0)
        };
        // The queue's setup wrote the first pages; the buffer is clean.
        assert!(!dirty(0x10000) && !dirty(0x11fff));
        mark(&guard, &request);
        assert!(dirty(0x10000) && dirty(0x11fff));
        assert!(!dirty(0x30000), "a page past the buffer was marked");
    }
}
