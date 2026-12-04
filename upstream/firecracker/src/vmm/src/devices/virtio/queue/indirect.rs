// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! Indirect descriptors (`VIRTIO_RING_F_INDIRECT_DESC`).
//!
//! Without them a request of many segments takes that many entries of the ring, and parallel
//! writers wait for room: a 128 KiB request took up to 34 of 256 entries. A device that offers the
//! feature takes a head whose descriptors are in a table of the guest's. The head must have no
//! `NEXT`, a non-zero length that is a multiple of 16 and at most the queue's size in entries, a
//! 16-aligned address, and lie in one guest memory region; a table that holds an indirect
//! descriptor is refused.

use std::mem::size_of;

use super::{Descriptor, DescriptorChain, VIRTQ_DESC_F_NEXT};
use crate::vstate::memory::GuestMemoryMmap;
use crate::vstate::memory_slice::GuestMemorySlice;

/// The descriptor flag of an indirect table.
pub const VIRTQ_DESC_F_INDIRECT: u16 = 0x4;
/// The feature bit of indirect descriptors.
pub const VIRTIO_RING_F_INDIRECT_DESC: u32 = 28;

/// Errors of an indirect table.
#[derive(Debug, thiserror::Error, displaydoc::Display, PartialEq, Eq)]
pub enum IndirectError {
    /// An indirect head also has NEXT
    Next,
    /// An indirect table of {0} bytes is empty, not of whole descriptors, or larger than the queue
    Length(u32),
    /// An indirect table at {0:#x} is not 16-aligned
    Unaligned(u64),
    /// An indirect table is not in one guest memory region
    Memory,
    /// An indirect table holds an indirect descriptor
    Nested,
}

impl DescriptorChain {
    /// Whether the descriptor names an indirect table.
    pub fn is_indirect(&self) -> bool {
        self.flags & VIRTQ_DESC_F_INDIRECT != 0
    }

    /// The chain of the indirect table this head names.
    pub fn indirect_chain(&self, mem: &GuestMemoryMmap) -> Result<DescriptorChain, IndirectError> {
        if self.flags & VIRTQ_DESC_F_NEXT != 0 {
            return Err(IndirectError::Next);
        }
        let entry = size_of::<Descriptor>() as u32;
        let entries = self.len / entry;
        if self.len == 0 || !self.len.is_multiple_of(entry) || entries > u32::from(self.queue_size)
        {
            return Err(IndirectError::Length(self.len));
        }
        if !self.addr.0.is_multiple_of(16) {
            return Err(IndirectError::Unaligned(self.addr.0));
        }
        let table = GuestMemorySlice::new(mem, self.addr, self.len as usize)
            .map_err(|_| IndirectError::Memory)?;
        let entries = u16::try_from(entries).map_err(|_| IndirectError::Length(self.len))?;
        let chain = DescriptorChain::checked_new(table, entries, 0)
            .ok_or(IndirectError::Length(self.len))?;
        if chain.into_iter().any(|desc| desc.is_indirect()) {
            return Err(IndirectError::Nested);
        }
        Ok(chain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::virtio::queue::VIRTQ_DESC_F_WRITE;
    use crate::devices::virtio::test_utils::{VirtQueue, default_mem};
    use crate::vstate::memory::{Bytes, GuestAddress};

    fn write_table(mem: &GuestMemoryMmap, at: u64, descs: &[Descriptor]) {
        for (i, desc) in descs.iter().enumerate() {
            mem.write_obj(*desc, GuestAddress(at + 16 * i as u64))
                .unwrap();
        }
    }

    #[test]
    fn test_indirect_chain() {
        let mem = default_mem();
        let vq = VirtQueue::new(GuestAddress(0), &mem, 16);
        let mut queue = vq.create_queue();
        write_table(
            &mem,
            0x8000,
            &[
                Descriptor {
                    addr: 0x1000,
                    len: 16,
                    flags: VIRTQ_DESC_F_NEXT,
                    next: 1,
                },
                Descriptor {
                    addr: 0x2000,
                    len: 4096,
                    flags: VIRTQ_DESC_F_NEXT | VIRTQ_DESC_F_WRITE,
                    next: 2,
                },
                Descriptor {
                    addr: 0x3000,
                    len: 1,
                    flags: VIRTQ_DESC_F_WRITE,
                    next: 0,
                },
            ],
        );
        vq.dtable[0].set(0x8000, 48, VIRTQ_DESC_F_INDIRECT, 0);
        vq.avail.ring[0].set(0);
        vq.avail.idx.set(1);
        let head = queue.pop().unwrap().unwrap();
        assert!(head.is_indirect());
        let chain = head.indirect_chain(&mem).unwrap();
        let descs: Vec<_> = chain.into_iter().map(|d| (d.addr.0, d.len)).collect();
        assert_eq!(descs, vec![(0x1000, 16), (0x2000, 4096), (0x3000, 1)]);
    }

    #[test]
    fn test_indirect_refusals() {
        let mem = default_mem();
        let vq = VirtQueue::new(GuestAddress(0), &mem, 16);
        let mut queue = vq.create_queue();
        let mut pop = |addr: u64, len: u32, flags: u16| {
            vq.dtable[0].set(addr, len, flags, 0);
            let idx = vq.avail.idx.get();
            vq.avail.ring[usize::from(idx % 16)].set(0);
            vq.avail.idx.set(idx.wrapping_add(1));
            queue.pop().unwrap().unwrap()
        };
        let head = pop(0x8000, 48, VIRTQ_DESC_F_INDIRECT | VIRTQ_DESC_F_NEXT);
        assert_eq!(head.indirect_chain(&mem).unwrap_err(), IndirectError::Next);
        let head = pop(0x8000, 0, VIRTQ_DESC_F_INDIRECT);
        assert_eq!(
            head.indirect_chain(&mem).unwrap_err(),
            IndirectError::Length(0)
        );
        let head = pop(0x8000, 40, VIRTQ_DESC_F_INDIRECT);
        assert_eq!(
            head.indirect_chain(&mem).unwrap_err(),
            IndirectError::Length(40)
        );
        let head = pop(0x8000, 17 * 16, VIRTQ_DESC_F_INDIRECT);
        assert_eq!(
            head.indirect_chain(&mem).unwrap_err(),
            IndirectError::Length(272)
        );
        let head = pop(0x8008, 32, VIRTQ_DESC_F_INDIRECT);
        assert_eq!(
            head.indirect_chain(&mem).unwrap_err(),
            IndirectError::Unaligned(0x8008)
        );
        write_table(
            &mem,
            0x9000,
            &[Descriptor {
                addr: 0xa000,
                len: 32,
                flags: VIRTQ_DESC_F_INDIRECT,
                next: 0,
            }],
        );
        let head = pop(0x9000, 16, VIRTQ_DESC_F_INDIRECT);
        assert_eq!(
            head.indirect_chain(&mem).unwrap_err(),
            IndirectError::Nested
        );
    }
}
