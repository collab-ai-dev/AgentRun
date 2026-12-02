// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! Requests of several data segments.
//!
//! Without `VIRTIO_BLK_F_SEG_MAX` a Linux guest gives each request one segment, so a transfer
//! whose pages are not contiguous reaches the device as one request per page. A local COW drive
//! offers the feature with `seg_max` the queue size less two (254): every data descriptor between
//! the header and the status of a read or a write becomes a segment of one request.

use super::super::io::{BlockIoError, FileEngine, FileEngineOk, RequestError, RequestOk};
use super::super::{SECTOR_SHIFT, SECTOR_SIZE, VirtioBlockError};
use super::{PendingRequest, Request, RequestType};
use crate::devices::virtio::block::virtio::BLOCK_QUEUE_SIZE;
use crate::devices::virtio::generated::virtio_blk::VIRTIO_BLK_F_SEG_MAX;
use crate::devices::virtio::queue::DescriptorChain;
use crate::vstate::memory::{GuestAddress, GuestMemoryMmap};

/// The most data segments of one request: the queue size less the header and the status.
pub const SEG_MAX: u32 = BLOCK_QUEUE_SIZE as u32 - 2;

/// Offers `VIRTIO_BLK_F_SEG_MAX`.
pub(crate) fn offer(avail_features: &mut u64) {
    *avail_features |= 1u64 << VIRTIO_BLK_F_SEG_MAX;
}

/// The `seg_max` of a drive with `avail_features`: `SEG_MAX` where it offers the feature, else
/// none.
pub(crate) fn seg_max(avail_features: u64) -> u32 {
    if avail_features & (1u64 << VIRTIO_BLK_F_SEG_MAX) != 0 {
        SEG_MAX
    } else {
        0
    }
}

/// Parses a read or a write of several data descriptors; answers none for a chain of at most one
/// data descriptor, which the single-segment parser takes.
pub(crate) fn parse_segments(
    head: &DescriptorChain,
    req: &Request,
    num_disk_sectors: u64,
) -> Result<Option<Request>, VirtioBlockError> {
    let Some(first) = head.next_descriptor() else {
        return Ok(None);
    };
    match first.next_descriptor() {
        Some(second) if second.has_next() => {}
        // Header, one data descriptor and the status, or fewer.
        _ => return Ok(None),
    }
    let to_memory = match req.r#type {
        RequestType::In => true,
        RequestType::Out => false,
        // Only a read or a write takes several segments.
        _ => return Err(VirtioBlockError::DescriptorChainTooShort),
    };
    let mut segments = Vec::new();
    let mut total: u32 = 0;
    let mut desc = first;
    let status = loop {
        if !desc.has_next() {
            break desc;
        }
        if desc.is_write_only() != to_memory {
            return Err(if to_memory {
                VirtioBlockError::UnexpectedReadOnlyDescriptor
            } else {
                VirtioBlockError::UnexpectedWriteOnlyDescriptor
            });
        }
        if segments.len() as u32 >= SEG_MAX {
            return Err(VirtioBlockError::InvalidDataLength);
        }
        total = total
            .checked_add(desc.len)
            .ok_or(VirtioBlockError::InvalidDataLength)?;
        segments.push((desc.addr, desc.len));
        desc = desc
            .next_descriptor()
            .ok_or(VirtioBlockError::DescriptorChainTooShort)?;
    };
    if !total.is_multiple_of(SECTOR_SIZE) {
        return Err(VirtioBlockError::InvalidDataLength);
    }
    let top = req
        .sector
        .checked_add(u64::from(total) >> SECTOR_SHIFT)
        .ok_or(VirtioBlockError::InvalidOffset)?;
    if top > num_disk_sectors {
        return Err(VirtioBlockError::InvalidOffset);
    }
    if !status.is_write_only() {
        return Err(VirtioBlockError::UnexpectedReadOnlyDescriptor);
    }
    if status.len < 1 {
        return Err(VirtioBlockError::DescriptorLengthTooSmall);
    }
    Ok(Some(Request {
        r#type: req.r#type,
        data_len: total,
        status_addr: status.addr,
        sector: req.sector,
        data_addr: segments[0].0,
        segments,
    }))
}

impl FileEngine {
    /// A read or a write of several segments: the local COW engine takes it whole, and the async
    /// engine (of a drive restored from a local COW drive) in one submission; another engine
    /// refuses it.
    pub(crate) fn transfer_segments(
        &mut self,
        to_memory: bool,
        offset: u64,
        mem: &GuestMemoryMmap,
        segments: &[(GuestAddress, u32)],
        req: PendingRequest,
    ) -> Result<FileEngineOk, RequestError<BlockIoError>> {
        match self {
            #[cfg(feature = "local-cow")]
            FileEngine::LocalCow(engine) => {
                let result = if to_memory {
                    engine.read(offset, mem, segments)
                } else {
                    engine.write(offset, mem, segments)
                };
                match result {
                    Ok(count) => Ok(FileEngineOk::Executed(RequestOk { req, count })),
                    Err(error) => Err(RequestError {
                        req,
                        error: BlockIoError::LocalCow(error),
                    }),
                }
            }
            FileEngine::Async(engine) => {
                match engine.push_segments(to_memory, offset, mem, segments, req) {
                    Ok(()) => Ok(FileEngineOk::Submitted),
                    Err(err) => Err(RequestError {
                        req: err.req,
                        error: BlockIoError::Async(err.error),
                    }),
                }
            }
            _ => {
                let _ = (to_memory, offset, mem, segments);
                Err(RequestError {
                    req,
                    error: BlockIoError::Sync(super::super::io::SyncIoError::Seek(
                        std::io::Error::from_raw_os_error(libc::EINVAL),
                    )),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::virtio::block::virtio::request::RequestHeader;
    use crate::devices::virtio::generated::virtio_blk::VIRTIO_BLK_T_IN;
    use crate::devices::virtio::queue::{VIRTQ_DESC_F_NEXT, VIRTQ_DESC_F_WRITE};
    use crate::devices::virtio::test_utils::{VirtQueue, default_mem};
    use crate::vstate::memory::Bytes;

    #[test]
    fn test_seg_max() {
        assert_eq!(SEG_MAX, 254);
        let mut features = 0;
        assert_eq!(seg_max(features), 0);
        offer(&mut features);
        assert_eq!(seg_max(features), 254);
    }

    #[test]
    fn test_parse_a_read_of_three_segments() {
        let mem = default_mem();
        let vq = VirtQueue::new(GuestAddress(0), &mem, 16);
        let mut queue = vq.create_queue();
        // Header, three data descriptors written by the device, the status.
        vq.dtable[0].set(0x1000, 16, VIRTQ_DESC_F_NEXT, 1);
        vq.dtable[1].set(0x2000, 512, VIRTQ_DESC_F_NEXT | VIRTQ_DESC_F_WRITE, 2);
        vq.dtable[2].set(0x4000, 1024, VIRTQ_DESC_F_NEXT | VIRTQ_DESC_F_WRITE, 3);
        vq.dtable[3].set(0x6000, 512, VIRTQ_DESC_F_NEXT | VIRTQ_DESC_F_WRITE, 4);
        vq.dtable[4].set(0x7000, 1, VIRTQ_DESC_F_WRITE, 0);
        vq.avail.ring[0].set(0);
        vq.avail.idx.set(1);
        mem.write_obj(RequestHeader::new(VIRTIO_BLK_T_IN, 8), GuestAddress(0x1000))
            .unwrap();
        let head = queue.pop().unwrap().unwrap();
        let req = Request::parse(&head, &mem, 1024).unwrap();
        assert_eq!(req.data_len, 2048);
        assert_eq!(
            req.segments,
            vec![
                (GuestAddress(0x2000), 512),
                (GuestAddress(0x4000), 1024),
                (GuestAddress(0x6000), 512)
            ]
        );
        assert_eq!(req.status_addr, GuestAddress(0x7000));

        // A segment of the wrong direction is refused.
        vq.dtable[2].set(0x4000, 1024, VIRTQ_DESC_F_NEXT, 3);
        vq.avail.ring[1].set(0);
        vq.avail.idx.set(2);
        let head = queue.pop().unwrap().unwrap();
        Request::parse(&head, &mem, 1024).unwrap_err();
    }
}
