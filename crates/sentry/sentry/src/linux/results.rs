//! Results that land at the enter: a handler's last write of its answer to application memory,
//! kept in page 1 of the thread's pages from offset 2,048 with a result-copy slot of page 0 each,
//! which the switcher copies out at the thread's next enter, in the order written. At most four
//! results and 2,048 bytes wait; past that the handler writes now.

use std::sync::atomic::Ordering;

use agentrun_aspace_sys::device::PageMapping;
use agentrun_aspace_sys::page::{
    DATA_PAGE_OFFSET, PAGE_SIZE, RESULT_COPY_SLOTS, RESULT_COPY_START, THREAD_PAGES_SIZE, offsets,
};
use agentrun_sentry_kernel::platform::{Errno, SysResult};

/// The bytes of page 1 the results may use.
const ROOM: usize = 2048;
/// One result-copy slot: address, length, offset.
const SLOT: usize = 16;
/// The words of page 0 the results' slots are written through.
const HEAD_WORDS: usize = PAGE_SIZE / 8;

// A slot is two words: the address, then the length (low half) and the offset (high half).
const _: () = {
    assert!(offsets::RESULT_COPIES.is_multiple_of(8));
    assert!(offsets::RESULT_COPIES + SLOT * RESULT_COPY_SLOTS <= PAGE_SIZE);
    assert!(offsets::RESULT_COPY_COUNT.is_multiple_of(4));
    assert!(DATA_PAGE_OFFSET + RESULT_COPY_START + ROOM <= THREAD_PAGES_SIZE);
    assert!(cfg!(target_endian = "little"));
};

/// The thread's waiting results: how many, the bytes used (each rounded up to 8), and the serial
/// of the space they are for. Two words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pending {
    pub count: u32,
    pub used: u32,
    pub serial: u64,
}

impl Pending {
    /// No result waits.
    pub const NONE: Pending = Pending {
        count: 0,
        used: 0,
        serial: 0,
    };
}

/// Where the next result of `len` bytes goes in page 1, or none when it does not fit.
#[inline]
pub fn place(p: &Pending, serial: u64, len: usize) -> Option<usize> {
    if len == 0 || p.count as usize >= RESULT_COPY_SLOTS || (p.count > 0 && p.serial != serial) {
        return None;
    }
    let room = ROOM.checked_sub(p.used as usize)?;
    (len <= room).then_some(RESULT_COPY_START + p.used as usize)
}

/// Keeps `bytes` for `addr`, for the space of `serial`; false where the handler must write now.
/// The bytes go into page 1 by one plain copy; the bytes of their last word past their end keep
/// their old value, since the switcher copies only the slot's length.
///
/// # Safety
///
/// `m` is the calling thread's own pages: no other thread reads or writes the results' room of
/// its page 1 during the call, and no enter runs.
#[allow(unsafe_code)]
#[inline]
pub unsafe fn defer(
    m: &PageMapping,
    p: &mut Pending,
    serial: u64,
    addr: u64,
    bytes: &[u8],
) -> bool {
    let Some(at) = place(p, serial, bytes.len()) else {
        return false;
    };
    // SAFETY: the caller's contract: the room of page 1 is this thread's alone during the call.
    if !unsafe { m.copy_private(DATA_PAGE_OFFSET + at, bytes) } {
        return false;
    }
    let head = m.head_words::<HEAD_WORDS>();
    let slot = (offsets::RESULT_COPIES + SLOT * p.count as usize) / 8;
    head[slot].store(addr, Ordering::Relaxed);
    head[slot + 1].store(bytes.len() as u64 | ((at as u64) << 32), Ordering::Relaxed);
    p.count += 1;
    p.used += bytes.len().div_ceil(8) as u32 * 8;
    p.serial = serial;
    m.head_word32::<{ offsets::RESULT_COPY_COUNT }>()
        .store(p.count, Ordering::Release);
    true
}

/// The waiting results, each its address and bytes, read back from the pages.
pub fn waiting(m: &PageMapping, p: &Pending) -> SysResult<Vec<(u64, Vec<u8>)>> {
    let mut out = Vec::with_capacity(p.count as usize);
    for k in 0..p.count as usize {
        let slot = offsets::RESULT_COPIES + SLOT * k;
        let addr = m.word64(slot).ok_or(Errno::EIO)?.load(Ordering::Relaxed);
        let len = m
            .word32(slot + 8)
            .ok_or(Errno::EIO)?
            .load(Ordering::Relaxed) as usize;
        let at = m
            .word32(slot + 12)
            .ok_or(Errno::EIO)?
            .load(Ordering::Relaxed) as usize;
        let mut bytes = Vec::with_capacity(len.div_ceil(8) * 8);
        for i in 0..len.div_ceil(8) {
            let w = m
                .word64(DATA_PAGE_OFFSET + at + 8 * i)
                .ok_or(Errno::EIO)?
                .load(Ordering::Relaxed);
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        bytes.truncate(len);
        out.push((addr, bytes));
    }
    Ok(out)
}

/// Forgets the waiting results: the count in page 0 and the thread's record.
pub fn clear(m: &PageMapping, p: &mut Pending) {
    if let Some(count) = m.word32(offsets::RESULT_COPY_COUNT) {
        count.store(0, Ordering::Relaxed);
    }
    *p = Pending::NONE;
}

#[cfg(test)]
#[path = "results.test.rs"]
mod tests;
