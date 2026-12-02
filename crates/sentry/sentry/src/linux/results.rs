//! Results that land at the enter: a handler's last write of its answer to application memory,
//! kept in page 1 of the thread's pages from offset 2,048 with a result-copy slot of page 0 each,
//! which the switcher copies out at the thread's next enter, in the order written. At most four
//! results and 2,048 bytes wait; past that the handler writes now.

use std::sync::atomic::Ordering;

use agentrun_aspace_sys::device::PageMapping;
use agentrun_aspace_sys::page::{DATA_PAGE_OFFSET, RESULT_COPY_SLOTS, RESULT_COPY_START, offsets};
use agentrun_sentry_kernel::platform::{Errno, SysResult};

/// The bytes of page 1 the results may use.
const ROOM: usize = 2048;
/// One result-copy slot: address, length, offset.
const SLOT: usize = 16;

/// The thread's waiting results: how many, the bytes used (each rounded up to 8), and the serial
/// of the space they are for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pending {
    pub count: usize,
    pub used: usize,
    pub serial: u64,
}

/// Where the next result of `len` bytes goes in page 1, or none when it does not fit.
pub fn place(p: &Pending, serial: u64, len: usize) -> Option<usize> {
    if len == 0 || p.count >= RESULT_COPY_SLOTS || (p.count > 0 && p.serial != serial) {
        return None;
    }
    let end = p.used.checked_add(len)?;
    (end <= ROOM).then_some(RESULT_COPY_START + p.used)
}

/// Keeps `bytes` for `addr`, for the space of `serial`; false where the handler must write now.
pub fn defer(m: &PageMapping, p: &mut Pending, serial: u64, addr: u64, bytes: &[u8]) -> bool {
    let Some(at) = place(p, serial, bytes.len()) else {
        return false;
    };
    let Ok(len) = u32::try_from(bytes.len()) else {
        return false;
    };
    for (i, chunk) in bytes.chunks(8).enumerate() {
        let mut w = [0u8; 8];
        w[..chunk.len()].copy_from_slice(chunk);
        let Some(word) = m.word64(DATA_PAGE_OFFSET + at + 8 * i) else {
            return false;
        };
        word.store(u64::from_le_bytes(w), Ordering::Relaxed);
    }
    let slot = offsets::RESULT_COPIES + SLOT * p.count;
    let (Some(a), Some(l), Some(o), Some(count)) = (
        m.word64(slot),
        m.word32(slot + 8),
        m.word32(slot + 12),
        m.word32(offsets::RESULT_COPY_COUNT),
    ) else {
        return false;
    };
    a.store(addr, Ordering::Relaxed);
    l.store(len, Ordering::Relaxed);
    o.store(at as u32, Ordering::Relaxed);
    p.count += 1;
    p.used += bytes.len().div_ceil(8) * 8;
    p.serial = serial;
    count.store(p.count as u32, Ordering::Release);
    true
}

/// The waiting results, each its address and bytes, read back from the pages.
pub fn waiting(m: &PageMapping, p: &Pending) -> SysResult<Vec<(u64, Vec<u8>)>> {
    let mut out = Vec::with_capacity(p.count);
    for k in 0..p.count {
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
    *p = Pending::default();
}

#[cfg(test)]
#[path = "results.test.rs"]
mod tests;
