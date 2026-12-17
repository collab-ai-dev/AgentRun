//! Reads and writes of application memory for the I/O calls: the checks of a range, vectors as
//! the kernel's `import_iovec` reads them, strings, and answers that land at the thread's return.

use agentrun_aspace_sys::abi::USER_TOP;

use crate::context::ThreadContext;
use crate::platform::{Errno, SysResult};
use crate::task::thread::WORK_TRACED;

/// The most bytes one read or write moves: `INT_MAX & !4095`.
pub const MAX_RW_COUNT: u64 = 0x7fff_f000;
/// The most vectors of a vectored call.
pub const UIO_MAXIOV: u64 = 1024;
/// The size of a `struct iovec`.
pub const IOVEC_SIZE: usize = 16;

/// The kernel's `access_ok`: a range that wraps or ends above the top of user space answers
/// `EFAULT`, also with no bytes; a length with its sign bit set never fits.
pub fn check_range(addr: u64, len: u64) -> SysResult<()> {
    match addr.checked_add(len) {
        Some(end) if end <= USER_TOP => Ok(()),
        _ => Err(Errno::EFAULT),
    }
}

/// Reads all of `buf` at `addr`: from the switcher's copy when it made one, else by a request.
pub fn read(ctx: &ThreadContext, addr: u64, buf: &mut [u8]) -> SysResult<()> {
    if buf.is_empty() {
        return Ok(());
    }
    check_range(addr, buf.len() as u64)?;
    if ctx.space.copied_bytes(addr, buf) {
        return Ok(());
    }
    ctx.space.read(addr, buf).map_err(|_| Errno::EFAULT)
}

/// Reads a native-endian `u64`.
pub fn read_u64(ctx: &ThreadContext, addr: u64) -> SysResult<u64> {
    let mut b = [0u8; 8];
    read(ctx, addr, &mut b)?;
    Ok(u64::from_ne_bytes(b))
}

/// Reads a native-endian `u32`.
pub fn read_u32(ctx: &ThreadContext, addr: u64) -> SysResult<u32> {
    let mut b = [0u8; 4];
    read(ctx, addr, &mut b)?;
    Ok(u32::from_ne_bytes(b))
}

/// Reads a native-endian `i32`.
pub fn read_i32(ctx: &ThreadContext, addr: u64) -> SysResult<i32> {
    Ok(read_u32(ctx, addr)? as i32)
}

/// Writes all of `bytes` at `addr` now.
pub fn write(ctx: &ThreadContext, addr: u64, bytes: &[u8]) -> SysResult<()> {
    if bytes.is_empty() {
        return Ok(());
    }
    check_range(addr, bytes.len() as u64)?;
    ctx.space.write(addr, bytes).map_err(|_| Errno::EFAULT)
}

/// Writes an answer that may land at the thread's return: a traced thread, or a space that
/// cannot defer, writes now.
pub fn land(ctx: &ThreadContext, addr: u64, bytes: &[u8]) -> SysResult<()> {
    if bytes.is_empty() {
        return Ok(());
    }
    if ctx.thread.work() & WORK_TRACED == 0 && ctx.space.defer_write(addr, bytes) {
        return Ok(());
    }
    write(ctx, addr, bytes)
}

/// Reads a NUL-terminated string of at most `max` bytes before its NUL: a longer one answers
/// `ENAMETOOLONG`, a fault `EFAULT`. Reads up to each page's end, so a string that ends just
/// before an unmapped page reads.
pub fn read_string(ctx: &ThreadContext, addr: u64, max: usize) -> SysResult<Vec<u8>> {
    let mut out = Vec::new();
    if ctx.space.copied_string(addr, &mut out) {
        if out.len() > max {
            return Err(Errno::ENAMETOOLONG);
        }
        return Ok(out);
    }
    out.clear();
    let mut at = addr;
    let mut chunk = [0u8; 256];
    loop {
        let to_page = 4096 - (at % 4096) as usize;
        let n = to_page.min(chunk.len());
        check_range(at, n as u64)?;
        read(ctx, at, &mut chunk[..n])?;
        if let Some(i) = chunk[..n].iter().position(|&b| b == 0) {
            out.extend_from_slice(&chunk[..i]);
            break;
        }
        out.extend_from_slice(&chunk[..n]);
        if out.len() > max {
            return Err(Errno::ENAMETOOLONG);
        }
        at += n as u64;
    }
    if out.len() > max {
        return Err(Errno::ENAMETOOLONG);
    }
    Ok(out)
}

/// The `(addr, len)` ranges of a call: one held in place, with no allocation, or many.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ranges {
    One([(u64, u64); 1]),
    Many(Vec<(u64, u64)>),
}

impl Default for Ranges {
    fn default() -> Ranges {
        Ranges::Many(Vec::new())
    }
}

impl std::ops::Deref for Ranges {
    type Target = [(u64, u64)];

    fn deref(&self) -> &[(u64, u64)] {
        match self {
            Ranges::One(r) => r,
            Ranges::Many(v) => v,
        }
    }
}

impl std::ops::DerefMut for Ranges {
    fn deref_mut(&mut self) -> &mut [(u64, u64)] {
        match self {
            Ranges::One(r) => r,
            Ranges::Many(v) => v,
        }
    }
}

impl From<Vec<(u64, u64)>> for Ranges {
    fn from(v: Vec<(u64, u64)>) -> Ranges {
        Ranges::Many(v)
    }
}

/// The vectors of a vectored call, cut as the kernel cuts them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vectors {
    /// `(addr, len)` of each vector, the cut lengths in place; empty vectors kept.
    pub ranges: Ranges,
    /// The total, at most [`MAX_RW_COUNT`].
    pub total: u64,
}

/// Reads `count` vectors at `addr` as `import_iovec` reads them: more than 1,024 `EINVAL`; the
/// array `EFAULT`; a length below 0 `EINVAL` (every entry is read before any range is checked);
/// then each range `EFAULT` past user space, even with no bytes; the total capped at
/// [`MAX_RW_COUNT`], which cuts the vector that crosses it and empties the later ones.
pub fn read_vectors(ctx: &ThreadContext, addr: u64, count: u64) -> SysResult<Vectors> {
    if count > UIO_MAXIOV {
        return Err(Errno::EINVAL);
    }
    if count == 0 {
        return Ok(Vectors::default());
    }
    let n = count as usize;
    let mut raw = vec![0u8; n * IOVEC_SIZE];
    read(ctx, addr, &mut raw)?;
    let mut ranges = Vec::with_capacity(n);
    for e in raw.chunks_exact(IOVEC_SIZE) {
        let base = u64::from_ne_bytes(e[..8].try_into().unwrap_or([0; 8]));
        let len = u64::from_ne_bytes(e[8..].try_into().unwrap_or([0; 8]));
        if (len as i64) < 0 {
            return Err(Errno::EINVAL);
        }
        ranges.push((base, len));
    }
    let mut total = 0u64;
    for r in ranges.iter_mut() {
        check_range(r.0, r.1)?;
        if r.1 > MAX_RW_COUNT - total {
            r.1 = MAX_RW_COUNT - total;
        }
        total += r.1;
    }
    Ok(Vectors {
        ranges: Ranges::Many(ranges),
        total,
    })
}

impl Vectors {
    /// One vector of one range.
    pub fn one(addr: u64, len: u64) -> Vectors {
        Vectors {
            ranges: Ranges::One([(addr, len)]),
            total: len,
        }
    }

    /// The non-empty ranges from byte `skip` on, at most `max_bytes` and `max_ranges`.
    pub fn window(&self, skip: u64, max_bytes: u64, max_ranges: usize) -> Vec<(u64, u64)> {
        self.window_iter(skip, max_bytes, max_ranges).collect()
    }

    /// [`Vectors::window`] as an iterator, with no list built.
    pub fn window_iter(
        &self,
        skip: u64,
        max_bytes: u64,
        max_ranges: usize,
    ) -> impl Iterator<Item = (u64, u64)> + '_ {
        let mut skip = skip;
        let mut left = max_bytes;
        self.ranges
            .iter()
            .filter_map(move |&(base, len)| {
                if left == 0 || len == 0 {
                    return None;
                }
                if skip >= len {
                    skip -= len;
                    return None;
                }
                let start = base + skip;
                let n = (len - skip).min(left);
                skip = 0;
                left -= n;
                Some((start, n))
            })
            .take(max_ranges)
    }

    /// Writes `bytes` across the vectors from byte `skip` on; answers the bytes written before
    /// the first fault, or `EFAULT` when none was.
    pub fn scatter(&self, ctx: &ThreadContext, skip: u64, bytes: &[u8]) -> SysResult<usize> {
        let mut done = 0usize;
        for (addr, len) in self.window_iter(skip, bytes.len() as u64, usize::MAX) {
            let n = len as usize;
            if let Err(e) = write(ctx, addr, &bytes[done..done + n]) {
                return if done > 0 { Ok(done) } else { Err(e) };
            }
            done += n;
        }
        Ok(done)
    }

    /// Reads at most `max` bytes from the vectors from byte `skip` on into `out`; answers the
    /// bytes read before the first fault, or `EFAULT` when none was.
    pub fn gather(
        &self,
        ctx: &ThreadContext,
        skip: u64,
        max: usize,
        out: &mut Vec<u8>,
    ) -> SysResult<usize> {
        out.clear();
        for (addr, len) in self.window_iter(skip, max as u64, usize::MAX) {
            let start = out.len();
            out.resize(start + len as usize, 0);
            if let Err(e) = read(ctx, addr, &mut out[start..]) {
                out.truncate(start);
                return if start > 0 { Ok(start) } else { Err(e) };
            }
        }
        Ok(out.len())
    }
}

#[cfg(test)]
#[path = "user.test.rs"]
mod tests;
