// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A received frame spread over several chains (`VIRTIO_NET_F_MRG_RXBUF`).
//!
//! Without merging, a guest with receive offloads posts each receive chain
//! large enough for a whole 64 KiB frame, 19 descriptors of pages, and refills
//! one such chain a frame. With merging it posts small buffers, and the device
//! spreads a frame over as many as it needs, writing their count in the first
//! chain's header. The device keeps the chains it parsed across wakes until
//! they offer 65562 bytes (the header, a 64 KiB frame and its link header),
//! so a wake costs the chains a frame used, not a parse of every chain a
//! frame could take. Each chain must be device-writable descriptors only, of
//! non-zero length, the first holding the virtio-net header; a bad chain is
//! returned with length 0 and the device fails. The device reads the TAP into
//! every pending buffer at once, distributes the bytes over the chains in
//! order, marking each dirty, writes `num_buffers` (u16 LE at header offset
//! 10) into the first chain, and publishes a frame's chains with one store of
//! the used index. It interrupts by the event-index rule
//! `(new - used_event - 1) < (new - old)`, read after a full fence.

use std::collections::VecDeque;
use std::io;
use std::num::Wrapping;
use std::os::unix::io::AsRawFd;
use std::sync::atomic::{Ordering, fence};

use log::error;
use rate_limiter::TokenType;
use smallvec::SmallVec;
use virtio_queue::{Queue, QueueOwnedT, QueueT};
use vm_memory::bitmap::Bitmap;
use vm_memory::{Address, Bytes, GuestAddress, GuestMemoryBackend};

use super::{NetQueuePair, NetQueuePairError, guest_ranges_to_iovecs};
use crate::{unregister_listener, vnet_hdr_len};

/// The bytes the pending chains must offer before the TAP is read: the
/// virtio-net header, a 64 KiB frame and its link header.
pub(crate) const WANT: usize = 65562;
/// The most buffers one read fills.
const MAX_IOVECS: usize = 1024;
const VRING_AVAIL_F_NO_INTERRUPT: u16 = 1;

/// A chain taken from the available ring and not used yet.
#[derive(Clone)]
struct Held {
    head: u16,
    ranges: SmallVec<[(GuestAddress, usize); 4]>,
    len: usize,
}

/// The receive state of a queue pair whose guest acked merging.
#[derive(Clone, Default)]
pub struct Merged {
    enabled: bool,
    held: VecDeque<Held>,
    offered: usize,
}

impl Merged {
    /// Merging is on where the guest acked `VIRTIO_NET_F_MRG_RXBUF`.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }
}

/// Takes chains from the available ring until the held ones offer
/// [`WANT`] bytes; answers whether they do.
fn hold<M: GuestMemoryBackend>(
    merged: &mut Merged,
    mem: &M,
    queue: &mut Queue,
) -> Result<bool, NetQueuePairError> {
    while merged.offered < WANT {
        let next = queue
            .iter(mem)
            .map_err(NetQueuePairError::QueueIteratorFailed)?
            .next();
        let Some(mut chain) = next else {
            // Notifications back on; a chain that came meanwhile is taken.
            if queue
                .enable_notification(mem)
                .map_err(NetQueuePairError::QueueEnableNotification)?
            {
                continue;
            }
            return Ok(false);
        };
        let head = chain.head_index();
        let mut held = Held {
            head,
            ranges: SmallVec::new(),
            len: 0,
        };
        let mut bad = false;
        let mut first = true;
        for desc in chain.by_ref() {
            if !desc.is_write_only()
                || desc.len() == 0
                || (first && (desc.len() as usize) < vnet_hdr_len())
            {
                bad = true;
                break;
            }
            first = false;
            held.ranges.push((desc.addr(), desc.len() as usize));
            held.len += desc.len() as usize;
        }
        if bad || held.ranges.is_empty() {
            error!("net: rx: an invalid receive chain (head {head})");
            queue
                .add_used(mem, head, 0)
                .map_err(NetQueuePairError::QueueAddUsed)?;
            return Err(NetQueuePairError::DescriptorChainInvalid);
        }
        merged.offered += held.len;
        merged.held.push_back(held);
    }
    Ok(true)
}

/// Writes used elements for the first `used.len()` held chains and publishes
/// them with one store of the used index.
fn publish<M: GuestMemoryBackend>(
    mem: &M,
    queue: &mut Queue,
    used: &[(u16, u32)],
) -> Result<u16, NetQueuePairError> {
    let ring = GuestAddress(queue.used_ring());
    let size = queue.size();
    let mut next = Wrapping(queue.next_used());
    for (head, len) in used {
        let slot = u64::from(next.0 % size);
        let element = ring
            .checked_add(4 + 8 * slot)
            .ok_or(NetQueuePairError::DescriptorChainInvalid)?;
        mem.write_obj(u32::from(*head), element)
            .map_err(NetQueuePairError::GuestMemory)?;
        mem.write_obj(*len, element.unchecked_add(4))
            .map_err(NetQueuePairError::GuestMemory)?;
        next += Wrapping(1);
    }
    queue.set_next_used(next.0);
    mem.store(next.0, ring.unchecked_add(2), Ordering::Release)
        .map_err(NetQueuePairError::GuestMemory)?;
    Ok(next.0)
}

/// Whether the guest asked to be interrupted for used entries `old..new`.
fn needs_interrupt<M: GuestMemoryBackend>(
    mem: &M,
    queue: &Queue,
    old: u16,
    new: u16,
) -> Result<bool, NetQueuePairError> {
    if old == new {
        return Ok(false);
    }
    fence(Ordering::SeqCst);
    let avail = GuestAddress(queue.avail_ring());
    if queue.event_idx_enabled() {
        let used_event: u16 = mem
            .load(
                avail.unchecked_add(4 + 2 * u64::from(queue.size())),
                Ordering::Acquire,
            )
            .map_err(NetQueuePairError::GuestMemory)?;
        Ok(new.wrapping_sub(used_event).wrapping_sub(1) < new.wrapping_sub(old))
    } else {
        let flags: u16 = mem
            .load(avail, Ordering::Acquire)
            .map_err(NetQueuePairError::GuestMemory)?;
        Ok(flags & VRING_AVAIL_F_NO_INTERRUPT == 0)
    }
}

/// The receive path of a queue pair with merging on; answers whether the
/// guest is to be interrupted.
pub(super) fn process_rx<M: GuestMemoryBackend>(
    pair: &mut NetQueuePair,
    mem: &M,
    queue: &mut Queue,
) -> Result<bool, NetQueuePairError> {
    let old = queue.next_used();
    let mut new = old;
    let mut tap_drained = false;
    loop {
        if pair
            .rx_rate_limiter
            .as_ref()
            .is_some_and(|r| r.is_blocked())
        {
            break;
        }
        if !hold(&mut pair.rx.merged, mem, queue)? {
            break;
        }
        let ranges: SmallVec<[(GuestAddress, usize); 32]> = pair
            .rx
            .merged
            .held
            .iter()
            .flat_map(|h| h.ranges.iter().copied())
            .take(MAX_IOVECS)
            .collect();
        let room: usize = ranges.iter().map(|(_, len)| len).sum();
        let iovecs = guest_ranges_to_iovecs(&ranges, mem)?;
        // SAFETY: the iovecs name guest memory the held chains lent the
        // device, mapped for the call.
        let read = unsafe {
            libc::readv(
                pair.tap.as_raw_fd(),
                iovecs.as_ptr(),
                iovecs.len() as libc::c_int,
            )
        };
        if read < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::WouldBlock {
                tap_drained = true;
                break;
            }
            error!("net: rx: failed reading from tap: {e}");
            return Err(NetQueuePairError::ReadTap(e));
        }
        let read = read as usize;
        if read < vnet_hdr_len() || read > room {
            // The tap tells a frame's whole length even where it cut it: a
            // frame larger than the room offered is dropped, the chains kept.
            error!("net: rx: dropping a frame of {read} bytes ({room} offered)");
            continue;
        }
        let merged = &mut pair.rx.merged;
        let mut remaining = read;
        let mut used: SmallVec<[(u16, u32); 32]> = SmallVec::new();
        let mut first_header = None;
        while remaining > 0 {
            let Some(chain) = merged.held.pop_front() else {
                break;
            };
            merged.offered -= chain.len;
            first_header.get_or_insert(chain.ranges[0].0);
            let take = remaining.min(chain.len);
            let mut left = take;
            for (addr, len) in &chain.ranges {
                if left == 0 {
                    break;
                }
                let n = left.min(*len);
                if let Ok(slice) = mem.get_slice(*addr, n) {
                    slice.bitmap().mark_dirty(0, n);
                }
                left -= n;
            }
            used.push((chain.head, take as u32));
            remaining -= take;
        }
        let header = first_header.ok_or(NetQueuePairError::DescriptorChainInvalid)?;
        let num_buffers = header
            .checked_add(10)
            .ok_or(NetQueuePairError::DescriptorInvalidHeader)?;
        mem.write_obj(used.len() as u16, num_buffers)
            .map_err(NetQueuePairError::GuestMemory)?;
        new = publish(mem, queue, &used)?;
        pair.rx.counter_bytes += Wrapping((read - vnet_hdr_len()) as u64);
        pair.rx.counter_frames += Wrapping(1);
        if let Some(limiter) = pair.rx_rate_limiter.as_mut() {
            limiter.consume(1, TokenType::Ops);
            limiter.consume(read as u64, TokenType::Bytes);
        }
    }
    // With too little room the device waits for the guest's buffers, not
    // for the tap.
    pair.rx_desc_avail = tap_drained || pair.rx.merged.offered >= WANT;
    let rate_limited = pair
        .rx_rate_limiter
        .as_ref()
        .is_some_and(|r| r.is_blocked());
    if pair.rx_tap_listening && (!pair.rx_desc_avail || rate_limited) {
        unregister_listener(
            pair.epoll_fd
                .ok_or(NetQueuePairError::DescriptorChainInvalid)?,
            pair.tap.as_raw_fd(),
            epoll::Events::EPOLLIN,
            u64::from(pair.tap_rx_event_id),
        )
        .map_err(NetQueuePairError::UnregisterListener)?;
        pair.rx_tap_listening = false;
    }
    pair.counters
        .rx_bytes
        .fetch_add(pair.rx.counter_bytes.0, Ordering::AcqRel);
    pair.counters
        .rx_frames
        .fetch_add(pair.rx.counter_frames.0, Ordering::AcqRel);
    pair.rx.counter_bytes = Wrapping(0);
    pair.rx.counter_frames = Wrapping(0);
    needs_interrupt(mem, queue, old, new)
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixDatagram;

    use virtio_bindings::virtio_ring::VRING_DESC_F_WRITE;
    use virtio_queue::desc::RawDescriptor;
    use virtio_queue::desc::split::Descriptor;
    use virtio_queue::mock::MockSplitQueue;
    use vm_memory::bitmap::AtomicBitmap;
    use vm_memory::{GuestMemoryMmap, GuestMemoryRegion};

    use super::*;
    use crate::{NetCounters, RxVirtio, Tap, TxVirtio};

    const BUF: u64 = 0x10000;
    const LEN: u32 = 4096;

    fn pair(frame: &[u8]) -> NetQueuePair {
        let (tx, rx) = UnixDatagram::pair().unwrap();
        rx.set_nonblocking(true).unwrap();
        tx.send(frame).unwrap();
        let tap = Tap::new_for_fuzzing(File::from(OwnedFd::from(rx)), "test");
        let mut rx_virtio = RxVirtio::new();
        rx_virtio.merged.set_enabled(true);
        NetQueuePair {
            tap_for_write_epoll: tap.clone(),
            tap,
            rx: rx_virtio,
            tx: TxVirtio::new(0),
            epoll_fd: None,
            rx_tap_listening: false,
            tx_tap_listening: false,
            counters: NetCounters::default(),
            tap_rx_event_id: 0,
            tap_tx_event_id: 0,
            rx_desc_avail: false,
            rx_rate_limiter: None,
            tx_rate_limiter: None,
            access_platform: None,
        }
    }

    #[test]
    fn a_frame_spreads_over_chains_published_at_once() {
        let mem =
            GuestMemoryMmap::<AtomicBitmap>::from_ranges(&[(GuestAddress(0), 0x40_0000)]).unwrap();
        let vq = MockSplitQueue::new(&mem, 32);
        // 20 chains of one page each: 80 KiB, more than a frame can take.
        let descs: Vec<RawDescriptor> = (0..20u64)
            .map(|i| {
                RawDescriptor::from(Descriptor::new(
                    BUF + i * 0x1000,
                    LEN,
                    VRING_DESC_F_WRITE as u16,
                    0,
                ))
            })
            .collect();
        vq.add_desc_chains(&descs, 0).unwrap();
        let mut queue: Queue = vq.create_queue().unwrap();
        let mut frame = vec![0u8; 6000];
        frame[5999] = 0xee;
        let mut pair = pair(&frame);

        process_rx(&mut pair, &mem, &mut queue).unwrap();

        // Two chains took the frame; the header names them.
        let num_buffers: u16 = mem.read_obj(GuestAddress(BUF + 10)).unwrap();
        assert_eq!(num_buffers, 2);
        let used = vq.used_addr();
        let used_idx: u16 = mem.read_obj(used.unchecked_add(2)).unwrap();
        assert_eq!(used_idx, 2);
        let first_len: u32 = mem.read_obj(used.unchecked_add(8)).unwrap();
        let second_len: u32 = mem.read_obj(used.unchecked_add(16)).unwrap();
        assert_eq!((first_len, second_len), (LEN, 6000 - LEN));
        let last: u8 = mem
            .read_obj(GuestAddress(BUF + 0x1000 + u64::from(6000 - LEN - 1)))
            .unwrap();
        assert_eq!(last, 0xee);
        // The written pages are dirty; the third buffer was not written.
        let bitmap = mem.find_region(GuestAddress(0)).unwrap().bitmap();
        assert!(bitmap.dirty_at((BUF + 0x1000) as usize));
        assert!(!bitmap.dirty_at((BUF + 0x2000) as usize));
        // Chains are held until they offer a frame's room again: 17 pages.
        assert_eq!(pair.rx.merged.held.len(), 17);
        assert!(pair.rx_desc_avail);
    }

    #[test]
    fn too_little_room_waits_for_buffers() {
        let mem =
            GuestMemoryMmap::<AtomicBitmap>::from_ranges(&[(GuestAddress(0), 0x40_0000)]).unwrap();
        let vq = MockSplitQueue::new(&mem, 32);
        let descs: Vec<RawDescriptor> = (0..4u64)
            .map(|i| {
                RawDescriptor::from(Descriptor::new(
                    BUF + i * 0x1000,
                    LEN,
                    VRING_DESC_F_WRITE as u16,
                    0,
                ))
            })
            .collect();
        vq.add_desc_chains(&descs, 0).unwrap();
        let mut queue: Queue = vq.create_queue().unwrap();
        let mut pair = pair(&[1u8; 100]);
        assert!(!process_rx(&mut pair, &mem, &mut queue).unwrap());
        assert!(!pair.rx_desc_avail);
        assert_eq!(pair.rx.merged.held.len(), 4);
    }

    #[test]
    fn a_chain_the_device_cannot_write_fails_the_device() {
        let mem =
            GuestMemoryMmap::<AtomicBitmap>::from_ranges(&[(GuestAddress(0), 0x40_0000)]).unwrap();
        let vq = MockSplitQueue::new(&mem, 32);
        vq.add_desc_chains(&[RawDescriptor::from(Descriptor::new(BUF, LEN, 0, 0))], 0)
            .unwrap();
        let mut queue: Queue = vq.create_queue().unwrap();
        let mut pair = pair(&[1u8; 100]);
        process_rx(&mut pair, &mem, &mut queue).unwrap_err();
        let used_idx: u16 = mem.read_obj(vq.used_addr().unchecked_add(2)).unwrap();
        assert_eq!(used_idx, 1, "the bad chain is returned");
    }
}
