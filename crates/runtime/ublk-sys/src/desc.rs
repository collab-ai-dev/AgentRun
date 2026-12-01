//! A queue's descriptor array, mapped read-only from its device's character device.

use std::io;
use std::os::fd::{AsRawFd, BorrowedFd};
use std::ptr::NonNull;

use crate::abi::{
    UBLK_IO_DESCRIPTOR_LEN, UBLK_MAX_QUEUE_DEPTH, UblkIoDescriptor, queue_descriptor_bytes,
    queue_descriptor_offset,
};

/// The descriptors of one queue: tag `t`'s request is the `t`-th descriptor, written by the
/// driver before it completes the tag's fetch.
#[derive(Debug)]
pub struct IoDescriptors {
    base: NonNull<UblkIoDescriptor>,
    len: usize,
    depth: u16,
}

// SAFETY: the mapping is shared read-only memory the kernel writes; every read is a volatile
// copy, so threads that share the handle share no Rust reference into it.
#[allow(unsafe_code)]
unsafe impl Send for IoDescriptors {}
// SAFETY: as for `Send`: the handle exposes only copies of the descriptors.
#[allow(unsafe_code)]
unsafe impl Sync for IoDescriptors {}

impl IoDescriptors {
    /// Maps the descriptors of queue `q_id`, of `depth` tags, from `device` (`/dev/ublkc<N>`).
    #[allow(unsafe_code)]
    pub fn map(device: BorrowedFd<'_>, q_id: u16, depth: u16) -> io::Result<Self> {
        if depth == 0 || depth > UBLK_MAX_QUEUE_DEPTH {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a queue depth of 1 to 4,096",
            ));
        }
        let page = rustix::param::page_size() as u64;
        let len = usize::try_from(queue_descriptor_bytes(depth, page))
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let offset = libc::off_t::try_from(queue_descriptor_offset(q_id, page))
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: a fresh read-only shared mapping of the device at the queue's slot; the
        // kernel checks the length and offset against the device and fails otherwise. Nothing
        // else refers to the address range it returns.
        let at = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ,
                libc::MAP_SHARED | libc::MAP_POPULATE,
                device.as_raw_fd(),
                offset,
            )
        };
        if at == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let base = NonNull::new(at.cast::<UblkIoDescriptor>())
            .ok_or_else(|| io::Error::other("mmap returned a null mapping"))?;
        Ok(IoDescriptors { base, len, depth })
    }

    /// The queue's depth.
    pub fn depth(&self) -> u16 {
        self.depth
    }

    /// A copy of tag `tag`'s descriptor; `None` past the depth.
    #[allow(unsafe_code)]
    pub fn get(&self, tag: u16) -> Option<UblkIoDescriptor> {
        if tag >= self.depth {
            return None;
        }
        debug_assert!(usize::from(tag) * UBLK_IO_DESCRIPTOR_LEN < self.len);
        // SAFETY: `tag` is below the depth, so the descriptor lies inside the mapping, which is
        // aligned to a page and holds descriptors back to back; the read is a volatile copy of
        // memory the kernel may write.
        Some(unsafe { self.base.as_ptr().add(usize::from(tag)).read_volatile() })
    }
}

impl Drop for IoDescriptors {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the mapping is this handle's own, of `len` bytes, and no reference into it
        // outlives the handle.
        unsafe {
            libc::munmap(self.base.as_ptr().cast(), self.len);
        }
    }
}
