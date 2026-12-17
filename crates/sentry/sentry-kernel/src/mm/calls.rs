//! The memory calls. Each makes its checks in the order of the Linux call, reads every limit kept
//! under the process state lock before it takes the map lock, holds the map lock across the
//! switcher's change and the record's, and changes the record only after the switcher did.

use std::sync::Arc;

use super::record::{
    AddressMap, Backing, HUGE, MapFile, Mapping, Named, PAGE, PROT_EXEC, PROT_READ, PROT_WRITE,
    USER_TOP, aligned, page_down, page_up,
};
use super::{SpaceMap, place};
use crate::context::ThreadContext;
use crate::fs::{self, FileKind};
use crate::lock::Lock;
use crate::platform::{Errno, SysResult};
use crate::refusal::RefusalKind;
use crate::sys::{CallTable, nr};
use crate::task::cred::CAP_IPC_LOCK;
use crate::task::rlimit::{RLIM_INFINITY, RLIMIT_AS, RLIMIT_DATA, RLIMIT_MEMLOCK};

pub const MAP_SHARED: u32 = 0x01;
pub const MAP_PRIVATE: u32 = 0x02;
pub const MAP_SHARED_VALIDATE: u32 = 0x03;
pub const MAP_TYPE: u32 = 0x0f;
pub const MAP_FIXED: u32 = 0x10;
pub const MAP_ANONYMOUS: u32 = 0x20;
pub const MAP_32BIT: u32 = 0x40;
pub const MAP_GROWSDOWN: u32 = 0x100;
pub const MAP_LOCKED: u32 = 0x2000;
pub const MAP_NORESERVE: u32 = 0x4000;
pub const MAP_POPULATE: u32 = 0x8000;
pub const MAP_NONBLOCK: u32 = 0x1_0000;
pub const MAP_HUGETLB: u32 = 0x4_0000;
pub const MAP_FIXED_NOREPLACE: u32 = 0x10_0000;
/// The flags a shared-validate file mapping may carry.
pub const MAP_VALIDATE_KNOWN: u32 = 0x7c07_f9f3;

pub const PROT_SEM: u64 = 0x8;
pub const PROT_GROWSDOWN: u64 = 0x0100_0000;
pub const PROT_GROWSUP: u64 = 0x0200_0000;

pub const MREMAP_MAYMOVE: u32 = 1;
pub const MREMAP_FIXED: u32 = 2;
pub const MREMAP_DONTUNMAP: u32 = 4;

pub const MADV_DONTNEED: i32 = 4;
pub const MADV_FREE: i32 = 8;
pub const MADV_DONTFORK: i32 = 10;
pub const MADV_DOFORK: i32 = 11;
pub const MADV_DONTDUMP: i32 = 16;
pub const MADV_DODUMP: i32 = 17;
pub const MADV_COLD: i32 = 20;
pub const MADV_PAGEOUT: i32 = 21;
pub const MADV_POPULATE_READ: i32 = 22;
pub const MADV_POPULATE_WRITE: i32 = 23;

pub const MLOCK_ONFAULT: u32 = 1;
pub const MCL_CURRENT: u32 = 1;
pub const MCL_FUTURE: u32 = 2;
pub const MCL_ONFAULT: u32 = 4;

pub const MS_ASYNC: u32 = 1;
pub const MS_INVALIDATE: u32 = 2;
pub const MS_SYNC: u32 = 4;

pub const MEMBARRIER_QUERY: u32 = 0;
pub const MEMBARRIER_GLOBAL: u32 = 1;
pub const MEMBARRIER_GLOBAL_EXPEDITED: u32 = 2;
pub const MEMBARRIER_REGISTER_GLOBAL_EXPEDITED: u32 = 4;
pub const MEMBARRIER_PRIVATE_EXPEDITED: u32 = 8;
pub const MEMBARRIER_REGISTER_PRIVATE_EXPEDITED: u32 = 16;
pub const MEMBARRIER_GET_REGISTRATIONS: u32 = 512;

/// One populate request asks at most this much.
pub const POPULATE_PIECE: u64 = 16 << 20;

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::MMAP, mmap);
    table.handle(nr::MUNMAP, munmap);
    table.handle(nr::MPROTECT, mprotect);
    table.handle(nr::PKEY_MPROTECT, pkey_mprotect);
    table.handle(nr::BRK, brk);
    table.handle(nr::MREMAP, mremap);
    table.handle(nr::MADVISE, madvise);
    table.handle(nr::MINCORE, mincore);
    table.handle(nr::MSYNC, msync);
    table.handle(nr::MLOCK, mlock);
    table.handle(nr::MLOCK2, mlock2);
    table.handle(nr::MUNLOCK, munlock);
    table.handle(nr::MLOCKALL, mlockall);
    table.handle(nr::MUNLOCKALL, munlockall);
    table.handle(nr::MEMBARRIER, membarrier);
    table.refuse(nr::PKEY_ALLOC, Errno::ENOSPC);
    table.refuse(nr::PKEY_FREE, Errno::EINVAL);
    table.refuse(nr::RSEQ, Errno::ENOSYS);
}

/// The limits a memory call reads under the process state lock, before the map lock.
#[derive(Clone, Copy, Debug)]
pub struct MemLimits {
    pub as_soft: u64,
    pub data_soft: u64,
    pub data_hard: u64,
    pub memlock_soft: u64,
    /// `CAP_IPC_LOCK`: the right to lock and no bound of the room.
    pub ipc_lock: bool,
}

impl MemLimits {
    pub fn of(ctx: &ThreadContext) -> MemLimits {
        let (as_lim, data, memlock) = {
            let s = ctx.process.state.lock();
            (
                s.rlimits.get(RLIMIT_AS),
                s.rlimits.get(RLIMIT_DATA),
                s.rlimits.get(RLIMIT_MEMLOCK),
            )
        };
        MemLimits {
            as_soft: as_lim.soft,
            data_soft: data.soft,
            data_hard: data.hard,
            memlock_soft: memlock.soft,
            ipc_lock: ctx.creds().has(CAP_IPC_LOCK),
        }
    }

    /// The right to lock: a soft `RLIMIT_MEMLOCK` above 0 or `CAP_IPC_LOCK`.
    pub fn may_lock(&self) -> bool {
        self.memlock_soft > 0 || self.ipc_lock
    }

    /// Whether `locked` pages fit the room.
    pub fn room_holds(&self, locked: u64) -> bool {
        self.ipc_lock || locked <= self.memlock_soft / PAGE
    }

    /// The kernel's `may_expand_vm` for data: the data pages plus `new_pages` within the soft
    /// limit, or within the hard one where the soft is 0.
    pub fn data_holds(&self, map: &AddressMap, new_pages: u64) -> bool {
        if self.data_soft == RLIM_INFINITY {
            return true;
        }
        let pages = map.data_pages().saturating_add(new_pages);
        if pages <= self.data_soft / PAGE {
            return true;
        }
        self.data_soft == 0 && pages <= self.data_hard / PAGE
    }

    /// Whether the mapped bytes less `replaced` plus `len` pass `RLIMIT_AS`.
    pub fn as_passes(&self, map: &AddressMap, replaced: u64, len: u64) -> bool {
        self.as_soft != RLIM_INFINITY
            && map.mapped().saturating_sub(replaced).saturating_add(len) > self.as_soft
    }
}

fn map_of(ctx: &ThreadContext) -> Arc<Lock<AddressMap>> {
    ctx.process.mm.map.get()
}

/// What a file mapping maps, as the descriptor subsystem answers it.
#[derive(Clone, Debug)]
pub struct MapSource {
    /// The file a mapping holds; none for `/dev/zero`.
    pub file: Option<Arc<MapFile>>,
    /// Open for reading and for writing.
    pub readable: bool,
    pub writable: bool,
    /// A regular file or a memfd.
    pub regular: bool,
    /// `/dev/zero`: anonymous memory after the file checks.
    pub zero: bool,
    pub noexec: bool,
    pub o_path: bool,
}

/// The mapping source of descriptor `fd`, from the thread's descriptor table: a regular file or
/// a memfd maps its real descriptor; `/dev/zero` maps anonymous memory after the file checks; any
/// other kind is no mapping source (`ENODEV` at the file checks).
pub fn map_source(ctx: &mut ThreadContext, fd: i32) -> SysResult<MapSource> {
    let file = fs::fd::file(ctx, fd)?;
    let zero = file.kind == FileKind::Device && file.path.as_deref() == Some(&b"/dev/zero"[..]);
    let regular = matches!(file.kind, FileKind::Regular | FileKind::MemFd) && file.real.is_some();
    let path: Arc<[u8]> = file.path.clone().unwrap_or_else(|| Arc::from(&b""[..]));
    let mapped = match (&file.real, zero) {
        (_, true) => None,
        (Some(real), false) => Some(Arc::new(MapFile {
            fd: real.clone(),
            path,
            dev: file.id.dev,
            ino: file.id.ino,
            sysv: None,
        })),
        (None, false) => None,
    };
    Ok(MapSource {
        file: mapped,
        readable: file.readable(),
        writable: file.writable(),
        regular,
        zero,
        // The mount the file's open went through, as it is now: a remount to `noexec` after the
        // open reaches the file even where the guest mount of its open stays as it was.
        noexec: file.through.as_ref().is_some_and(|t| t.noexec()),
        o_path: file.is_path(),
    })
}

/// Whether the thread must stop a populate: it was interrupted and its process ends.
fn populate_stops(ctx: &ThreadContext) -> bool {
    ctx.thread.interrupted() && ctx.process.state.lock().exiting.is_some()
}

/// Populates `[start, start + len)` in requests of at most 16 MiB. Answers `EINTR` when the
/// process ends between two requests.
pub fn populate(ctx: &ThreadContext, start: u64, len: u64, write: bool) -> SysResult<()> {
    let advice = if write {
        MADV_POPULATE_WRITE
    } else {
        MADV_POPULATE_READ
    };
    let end = start.saturating_add(len);
    let mut at = start;
    while at < end {
        if populate_stops(ctx) {
            return Err(Errno::EINTR);
        }
        let piece = (end - at).min(POPULATE_PIECE);
        ctx.space.advise(at, piece, advice)?;
        at += piece;
    }
    Ok(())
}

/// `mmap`.
pub fn mmap(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    let len = ctx.arg(1);
    let prot = ctx.arg(2);
    let flags = ctx.arg_u32(3);
    let fd = ctx.arg_i32(4);
    let offset = ctx.arg(5);
    // 1. The offset and the protection.
    if !aligned(offset) || prot & !u64::from(PROT_READ | PROT_WRITE | PROT_EXEC) != 0 {
        return Err(Errno::EINVAL);
    }
    let prot = prot as u32;
    // 2. The type.
    let kind = flags & MAP_TYPE;
    let shared = match kind {
        MAP_SHARED | MAP_SHARED_VALIDATE => true,
        MAP_PRIVATE => false,
        _ => return Err(Errno::EINVAL),
    };
    let anon = flags & MAP_ANONYMOUS != 0;
    // 3. Huge pages: refused, counted.
    if flags & MAP_HUGETLB != 0 {
        if !anon {
            map_source(ctx, fd)?;
        }
        let size = (flags >> 26) & 0x3f;
        let e = if anon && len != 0 && matches!(size, 0 | 21 | 30) {
            Errno::ENOMEM
        } else {
            Errno::EINVAL
        };
        return Err(ctx.refuse(RefusalKind::HugeMap, e));
    }
    // 4. The descriptor.
    let source = if anon {
        None
    } else {
        Some(map_source(ctx, fd)?)
    };
    // 5. Anonymous shared-validate; a growing shared mapping.
    if anon && kind == MAP_SHARED_VALIDATE {
        return Err(Errno::EINVAL);
    }
    let grows = flags & MAP_GROWSDOWN != 0;
    if grows && (shared || source.as_ref().is_some_and(|s| s.zero)) {
        return Err(Errno::EINVAL);
    }
    // 6. The file's checks.
    if let Some(s) = &source {
        if s.o_path {
            return Err(Errno::EBADF);
        }
        if offset.checked_add(len).is_none_or(|e| e > i64::MAX as u64) {
            return Err(Errno::EOVERFLOW);
        }
        if kind == MAP_SHARED_VALIDATE && flags & !MAP_VALIDATE_KNOWN != 0 {
            return Err(Errno::EOPNOTSUPP);
        }
        if (shared && prot & PROT_WRITE != 0 && !s.writable) || !s.readable {
            return Err(Errno::EACCES);
        }
        if !s.regular && !s.zero {
            return Err(Errno::ENODEV);
        }
        if prot & PROT_EXEC != 0 && s.noexec {
            return Err(Errno::EPERM);
        }
        if grows {
            return Err(Errno::EINVAL);
        }
    }
    // 7. The right to lock.
    let limits = MemLimits::of(ctx);
    let locked = flags & MAP_LOCKED != 0;
    if locked && !limits.may_lock() {
        return Err(Errno::EPERM);
    }
    let map_limit = ctx.kernel.mm.map_limit();
    let rounded = page_up(len);
    let map = map_of(ctx);
    let mut m = map.lock();
    // 8. The count of mappings.
    if m.over_count(0, None, map_limit) {
        return Err(Errno::ENOMEM);
    }
    // 9. The locked room.
    let pages = rounded.unwrap_or(u64::MAX) / PAGE;
    if (locked || m.mcl_future) && !limits.room_holds(m.locked_pages().saturating_add(pages)) {
        return Err(Errno::EAGAIN);
    }
    // 10 and 11. The place.
    let fixed = flags & (MAP_FIXED | MAP_FIXED_NOREPLACE) != 0;
    if len == 0 {
        return Err(Errno::EINVAL);
    }
    let len = match rounded {
        Some(l) if l <= USER_TOP => l,
        _ => return Err(Errno::ENOMEM),
    };
    let file_offset = source.as_ref().filter(|s| !s.zero).map(|_| offset);
    let at = if fixed {
        if !aligned(addr) {
            return Err(Errno::EINVAL);
        }
        if addr.checked_add(len).is_none_or(|e| e > USER_TOP) {
            return Err(Errno::ENOMEM);
        }
        if flags & MAP_FIXED_NOREPLACE != 0 && m.any_overlap(addr, addr + len) {
            return Err(Errno::EEXIST);
        }
        if m.reserved_hit(addr, addr + len, false) {
            return Err(Errno::ENOMEM);
        }
        addr
    } else if flags & MAP_32BIT != 0 {
        let (lo, hi) = place::WINDOW_32BIT;
        m.find_free_up(len, lo, hi).ok_or(Errno::ENOMEM)?
    } else {
        place_mapping(
            &m,
            addr,
            len,
            file_offset,
            anon || source.as_ref().is_some_and(|s| s.zero),
        )
        .ok_or(Errno::ENOMEM)?
    };
    let end = at + len;
    // 12. RLIMIT_AS, a replaced range counted once.
    let replaced = if fixed { m.bytes_in(at, end) } else { 0 };
    if limits.as_passes(&m, replaced, len) {
        return Err(Errno::ENOMEM);
    }
    // 13. The limit of data.
    if !shared && prot & PROT_WRITE != 0 && !grows {
        let replaced_data = if fixed { m.data_bytes_in(at, end) } else { 0 };
        if !limits.data_holds(&m, len.saturating_sub(replaced_data) / PAGE) {
            return Err(Errno::ENOMEM);
        }
    }
    // 14. The switcher maps, then the record.
    let real = source.as_ref().and_then(|s| s.file.as_ref());
    ctx.space.map(&SpaceMap {
        addr: at,
        len,
        offset: real.map_or(0, |_| offset),
        prot,
        shared,
        noreserve: flags & MAP_NORESERVE != 0,
        populate: false,
        fd: real.map(|f| f.fd.raw()),
    })?;
    let backing = match real {
        Some(f) => Backing::File(Arc::clone(f)),
        None if shared => Backing::Shared {
            object: ctx.kernel.mm.new_object(),
        },
        None => Backing::Anon,
    };
    let may_write = match &source {
        Some(s) if shared => s.writable,
        _ => true,
    };
    let record = Mapping {
        start: at,
        end,
        prot,
        shared,
        backing,
        offset: real.map_or(0, |_| offset),
        policy: 0,
        name: None,
        // 15. Locked by `MAP_LOCKED` or `MCL_FUTURE`.
        locked: locked || m.mcl_future,
        may_write,
        may_exec: !source.as_ref().is_some_and(|s| s.noexec),
        dont_fork: false,
        dont_dump: false,
    };
    m.cut(at, end);
    m.insert(record);
    drop(m);
    // 16. The populate, whose answer the call does not take.
    if flags & MAP_POPULATE != 0 && flags & MAP_NONBLOCK == 0 && prot != 0 {
        let _ = populate(ctx, at, len, !shared && prot & PROT_WRITE != 0);
    }
    Ok(at)
}

/// The place of a mapping that names no fixed address: the hint when it is free, else the
/// free-range search, with huge-page alignment where it qualifies.
pub fn place_mapping(
    m: &AddressMap,
    hint: u64,
    len: u64,
    file_offset: Option<u64>,
    anon: bool,
) -> Option<u64> {
    let hint = page_down(hint);
    if hint >= super::record::LOWEST
        && hint.checked_add(len).is_some_and(|e| e <= USER_TOP)
        && m.free(hint, hint + len)
    {
        return Some(hint);
    }
    let top = m.layout.mmap_top;
    let huge = match file_offset {
        // A file mapping whose range covers a whole 2 MiB block of its file.
        Some(off) => {
            let first = off.checked_add(HUGE - 1).map(|v| v & !(HUGE - 1));
            first.is_some_and(|b| b.checked_add(HUGE).is_some_and(|e| e <= off + len))
        }
        None => anon && hint == 0 && len.is_multiple_of(HUGE),
    };
    if huge && let Some(at) = m.find_free_huge(len, top, file_offset.unwrap_or(0)) {
        return Some(at);
    }
    m.find_free(len, top)
}

/// `munmap`.
pub fn munmap(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    let len = ctx.arg(1);
    if !aligned(addr) || len == 0 {
        return Err(Errno::EINVAL);
    }
    let len = page_up(len).ok_or(Errno::EINVAL)?;
    let end = addr.checked_add(len).ok_or(Errno::EINVAL)?;
    if end > USER_TOP {
        return Err(Errno::EINVAL);
    }
    let map = map_of(ctx);
    let mut m = map.lock();
    ctx.space.unmap(addr, len)?;
    m.cut(addr, end);
    Ok(0)
}

/// `mprotect`.
pub fn mprotect(ctx: &mut ThreadContext) -> SysResult<u64> {
    protect(ctx, ctx.arg(0), ctx.arg(1), ctx.arg(2), None)
}

/// `pkey_mprotect`: a key other than 0 or -1 answers `EINVAL` with the protection bits.
pub fn pkey_mprotect(ctx: &mut ThreadContext) -> SysResult<u64> {
    protect(
        ctx,
        ctx.arg(0),
        ctx.arg(1),
        ctx.arg(2),
        Some(ctx.arg_i32(3)),
    )
}

fn protect(
    ctx: &mut ThreadContext,
    addr: u64,
    len: u64,
    prot: u64,
    key: Option<i32>,
) -> SysResult<u64> {
    // 1.
    let down = prot & PROT_GROWSDOWN != 0;
    let up = prot & PROT_GROWSUP != 0;
    if (down && up) || !aligned(addr) {
        return Err(Errno::EINVAL);
    }
    // 2.
    if len == 0 {
        return Ok(0);
    }
    // 3.
    let len = page_up(len).ok_or(Errno::ENOMEM)?;
    let mut end = addr.checked_add(len).ok_or(Errno::ENOMEM)?;
    // 4.
    let known =
        u64::from(PROT_READ | PROT_WRITE | PROT_EXEC) | PROT_SEM | PROT_GROWSDOWN | PROT_GROWSUP;
    if prot & !known != 0 || key.is_some_and(|k| k != 0 && k != -1) {
        return Err(Errno::EINVAL);
    }
    let new_prot = (prot as u32) & (PROT_READ | PROT_WRITE | PROT_EXEC);
    // The limits matter only where the data limit binds: with none, a new data part holds.
    let limits = (ctx.process.data_limit() != RLIM_INFINITY).then(|| MemLimits::of(ctx));
    let map_limit = ctx.kernel.mm.map_limit();
    let map = map_of(ctx);
    let mut m = map.lock();
    let mut start = addr;
    // 5. The growth flags.
    if down || up {
        let first = m.overlapping(start, end).next().cloned();
        let Some(first) = first else {
            return Err(Errno::ENOMEM);
        };
        if up {
            return Err(if first.start > addr {
                Errno::ENOMEM
            } else {
                Errno::EINVAL
            });
        }
        if !first.is_stack() {
            return Err(Errno::EINVAL);
        }
        start = first.start;
        end = end.max(start);
    }
    // One step of the walk, over a record from `at` to `piece_end`: the rights, then the data
    // limit of a part that becomes writable.
    let mut added_data = 0u64;
    let mut step = |m: &AddressMap, r: &Mapping, at: u64, piece_end: u64| -> Option<Errno> {
        if (r.shared && !r.may_write && new_prot & PROT_WRITE != 0)
            || (!r.may_exec && new_prot & PROT_EXEC != 0)
        {
            return Some(Errno::EACCES);
        }
        if let Some(limits) = &limits
            && !r.shared
            && !r.is_stack()
            && r.prot & PROT_WRITE == 0
            && new_prot & PROT_WRITE != 0
        {
            let part = piece_end - at;
            if !limits.as_passes(m, 0, part) && !limits.data_holds(m, (added_data + part) / PAGE) {
                return Some(Errno::ENOMEM);
            }
            added_data += part;
        }
        None
    };
    // 6 and 7 inside one record: one look serves the count of splits and the walk.
    if !(down || up)
        && let Some(r) = m.find(start)
        && r.end >= end
    {
        let splits = usize::from(r.start < start) + usize::from(r.end > end);
        if splits == 0 || m.count() + splits <= map_limit {
            if let Some(e) = step(&m, r, start, end) {
                return Err(e);
            }
            ctx.space.protect(start, end - start, new_prot)?;
            m.update(start, end, |r| r.prot = new_prot);
            return Ok(0);
        }
    }
    // 6. The splits.
    if m.over_count(0, Some((start, end)), map_limit) {
        return Err(Errno::ENOMEM);
    }
    // 7. The walk.
    let mut at = start;
    let mut failure = None;
    let pieces: Vec<Mapping> = m.overlapping(start, end).cloned().collect();
    for r in &pieces {
        if r.start > at {
            failure = Some(Errno::ENOMEM);
            break;
        }
        let piece_end = r.end.min(end);
        if let Some(e) = step(&m, r, at, piece_end) {
            failure = Some(e);
            break;
        }
        at = piece_end;
    }
    if failure.is_none() && at < end {
        failure = Some(Errno::ENOMEM);
    }
    // 8. The switcher protects the part the walk passed; the record follows that part.
    if at > start {
        ctx.space.protect(start, at - start, new_prot)?;
        m.update(start, at, |r| r.prot = new_prot);
    }
    match failure {
        Some(e) => Err(e),
        None => Ok(0),
    }
}

/// `brk`: every refusal answers the old end.
pub fn brk(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    let limits = MemLimits::of(ctx);
    let map_limit = ctx.kernel.mm.map_limit();
    let map = map_of(ctx);
    let mut m = map.lock();
    let old = m.brk_end;
    if addr < m.brk_start {
        return Ok(old);
    }
    if limits.data_soft != RLIM_INFINITY
        && (addr - m.brk_start).saturating_add(m.data_len) > limits.data_soft
    {
        return Ok(old);
    }
    let Some(new_page) = page_up(addr) else {
        return Ok(old);
    };
    let old_page = page_up(old).unwrap_or(old);
    if new_page == old_page {
        m.brk_end = addr;
        return Ok(addr);
    }
    if new_page < old_page {
        if ctx.space.unmap(new_page, old_page - new_page).is_err() {
            return Ok(old);
        }
        m.cut(new_page, old_page);
        m.brk_end = addr;
        return Ok(addr);
    }
    let growth = new_page - old_page;
    if m.over_count(0, None, map_limit) {
        return Ok(old);
    }
    let soft_pages = limits.data_soft / PAGE;
    if limits.data_soft != RLIM_INFINITY
        && m.data_pages().saturating_add(growth / PAGE) > soft_pages
    {
        return Ok(old);
    }
    if m.mcl_future && !limits.room_holds(m.locked_pages() + growth / PAGE) {
        return Ok(old);
    }
    if new_page > USER_TOP
        || m.any_overlap(old_page, new_page)
        || m.reserved_hit(old_page, new_page, false)
        || limits.as_passes(&m, 0, growth)
    {
        return Ok(old);
    }
    let req = SpaceMap {
        addr: old_page,
        len: growth,
        prot: PROT_READ | PROT_WRITE,
        ..SpaceMap::default()
    };
    if ctx.space.map(&req).is_err() {
        return Ok(old);
    }
    let mut heap = Mapping::named(old_page, new_page, PROT_READ | PROT_WRITE, Named::Heap);
    heap.locked = m.mcl_future;
    let before = m
        .find(old_page.wrapping_sub(1))
        .filter(|b| b.end == old_page && b.named_as() == Some(Named::Heap))
        .cloned();
    match before {
        Some(b) if same_but_place(&b, &heap) => {
            m.cut(b.start, b.end);
            heap.start = b.start;
            m.insert(heap);
        }
        _ => {
            m.insert(heap);
        }
    }
    m.brk_end = addr;
    Ok(addr)
}

/// Whether two `[heap]` records agree in everything but their place.
fn same_but_place(a: &Mapping, b: &Mapping) -> bool {
    a.prot == b.prot
        && a.shared == b.shared
        && a.policy == b.policy
        && a.name == b.name
        && a.locked == b.locked
        && a.may_write == b.may_write
        && a.may_exec == b.may_exec
        && a.dont_fork == b.dont_fork
        && a.dont_dump == b.dont_dump
}

/// `mremap`.
pub fn mremap(ctx: &mut ThreadContext) -> SysResult<u64> {
    let old = ctx.arg(0);
    let old_len_arg = ctx.arg(1);
    let new_len_arg = ctx.arg(2);
    let flags = ctx.arg_u32(3);
    let new_addr = ctx.arg(4);
    // 1.
    if flags & MREMAP_DONTUNMAP != 0 {
        return Err(Errno::EINVAL);
    }
    let fixed = flags & MREMAP_FIXED != 0;
    let may_move = flags & MREMAP_MAYMOVE != 0;
    let limits = MemLimits::of(ctx);
    let map_limit = ctx.kernel.mm.map_limit();
    let map = map_of(ctx);
    let mut m = map.lock();
    // 2. A locked growth past the room.
    let old_len_r = page_up(old_len_arg);
    let new_len_r = page_up(new_len_arg);
    if let (Some(ol), Some(nl)) = (old_len_r, new_len_r)
        && nl > ol
        && m.find(old).is_some_and(|r| r.locked)
        && !limits.room_holds(m.locked_pages() + (nl - ol) / PAGE)
    {
        return Err(Errno::EAGAIN);
    }
    // 4. The count before a fixed move.
    if fixed && m.over_count(5, None, map_limit.saturating_sub(1)) {
        return Err(Errno::ENOMEM);
    }
    // 5.
    if !aligned(old) || new_len_arg == 0 {
        return Err(Errno::EINVAL);
    }
    if flags & !(MREMAP_MAYMOVE | MREMAP_FIXED) != 0 || (fixed && !may_move) {
        return Err(Errno::EINVAL);
    }
    let (Some(old_len), Some(new_len)) = (old_len_r, new_len_r) else {
        return Err(Errno::EINVAL);
    };
    let old_end = old.checked_add(old_len).ok_or(Errno::EFAULT)?;
    let first = m.find(old).cloned().ok_or(Errno::EFAULT)?;
    // 6. A fixed place.
    if fixed {
        let bad = !aligned(new_addr)
            || new_len > USER_TOP
            || new_addr.checked_add(new_len).is_none_or(|e| e > USER_TOP)
            || (new_addr < old_end && new_addr + new_len > old)
            || m.reserved_hit(new_addr, new_addr + new_len, false);
        if bad {
            return Err(Errno::EINVAL);
        }
        // A copy (old length 0) onto its own source: the place is unmapped first, and then the
        // source is gone.
        if old_len == 0 && new_addr <= old && old < new_addr + new_len {
            ctx.space.unmap(new_addr, new_len)?;
            m.cut(new_addr, new_addr + new_len);
            return Err(Errno::EFAULT);
        }
    }
    // 7.
    let new_end = old.checked_add(new_len).ok_or(Errno::ENOMEM)?;
    // 8. A shrink in place.
    if !fixed && new_len <= old_len {
        if new_len < old_len {
            ctx.space.unmap(new_end, old_len - new_len)?;
            m.cut(new_end, old_end);
        }
        return Ok(old);
    }
    // 9. The range is one mapping.
    let span: Vec<Mapping> = if old_len == 0 {
        vec![first.clone()]
    } else {
        m.overlapping(old, old_end).cloned().collect()
    };
    let one = span.len() == 1 && first.end >= old_end;
    if !one {
        let follows = span.windows(2).all(|w| w[0].agrees_with(&w[1]))
            && span.first().is_some_and(|r| r.start <= old)
            && span.last().is_some_and(|r| r.end >= old_end);
        if fixed && new_len == old_len {
            return move_each(ctx, &mut m, &span, old, old_end, new_addr);
        }
        if fixed || !follows {
            return Err(Errno::EFAULT);
        }
    }
    // 10.
    if old_len == 0 && !first.shared {
        return Err(Errno::EINVAL);
    }
    if new_len > old_len && first.named_as().is_some_and(Named::is_vdso) {
        return Err(Errno::EFAULT);
    }
    // An AIO context's page does not grow.
    if crate::io::aio::refuses_growth(&m, old, old_len, new_len) {
        return Err(Errno::EFAULT);
    }
    // 11.
    let growth = new_len.saturating_sub(old_len);
    let replaced = if fixed {
        m.bytes_in(new_addr, new_addr + new_len)
    } else {
        0
    };
    if limits.as_passes(&m, replaced, growth) {
        return Err(Errno::ENOMEM);
    }
    if first.is_data() && growth > 0 && !limits.data_holds(&m, growth / PAGE) {
        return Err(Errno::ENOMEM);
    }
    let mut whole = first.part(old, old_end.max(old));
    whole.end = old + old_len;
    // 12. Grow in place.
    if !fixed
        && old_len > 0
        && new_end <= USER_TOP
        && m.free(old_end, new_end)
        && m.starting_at(old_end).is_none()
    {
        ctx.space.remap(old, old_len, None, new_len)?;
        m.cut(old, old_end);
        whole.end = new_end;
        m.insert(whole);
        return Ok(old);
    }
    // 13.
    if !may_move {
        return Err(Errno::ENOMEM);
    }
    // 14. The move.
    let dest = if fixed {
        new_addr
    } else {
        let off = match whole.backing {
            Backing::File(_) => Some(whole.offset),
            _ => None,
        };
        place_mapping(&m, 0, new_len, off, off.is_none()).ok_or(Errno::ENOMEM)?
    };
    match ctx.space.remap(old, old_len, Some(dest), new_len) {
        Ok(()) => {
            m.cut(dest, dest + new_len);
            if old_len > 0 {
                m.cut(old, old_end);
            }
            whole.start = dest;
            whole.end = dest + new_len;
            m.insert(whole);
            crate::io::aio::moved(&mut m, old, old_len.min(new_len), dest);
            Ok(dest)
        }
        Err(e) if e == Errno::EFAULT || e == Errno::EINVAL || e == Errno::ENOMEM => {
            // Taken as a refusal after the guest kernel unmapped the place.
            if fixed {
                m.cut(dest, dest + new_len);
            }
            if new_len < old_len {
                m.cut(old + new_len, old_end);
            }
            Err(e)
        }
        Err(e) => Err(e),
    }
}

/// A fixed move of the same length over several records: each moves in turn by the same
/// distance, in address order; a failure ends the call with the records before it moved.
fn move_each(
    ctx: &ThreadContext,
    m: &mut AddressMap,
    span: &[Mapping],
    old: u64,
    old_end: u64,
    new_addr: u64,
) -> SysResult<u64> {
    for r in span {
        let part = r.part(old, old_end);
        let to = new_addr + (part.start - old);
        match ctx
            .space
            .remap(part.start, part.len(), Some(to), part.len())
        {
            Ok(()) => {
                m.cut(to, to + part.len());
                m.cut(part.start, part.end);
                let mut moved = part.clone();
                moved.start = to;
                moved.end = to + part.len();
                m.insert(moved);
                crate::io::aio::moved(m, part.start, part.len(), to);
            }
            Err(e) => {
                if e == Errno::EFAULT || e == Errno::EINVAL || e == Errno::ENOMEM {
                    m.cut(to, to + part.len());
                }
                return Err(e);
            }
        }
    }
    Ok(new_addr)
}

/// Whether the kernel knows `advice`.
const fn known_advice(advice: i32) -> bool {
    matches!(advice, 0..=4 | 8..=25 | 102 | 103)
}

/// `madvise`.
pub fn madvise(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    let len = ctx.arg(1);
    let advice = ctx.arg_i32(2);
    // 1.
    if !known_advice(advice) || !aligned(addr) {
        return Err(Errno::EINVAL);
    }
    // 2.
    if len == 0 {
        return Ok(0);
    }
    // 3.
    let len = page_up(len).ok_or(Errno::EINVAL)?;
    let end = addr.checked_add(len).ok_or(Errno::EINVAL)?;
    let map_limit = ctx.kernel.mm.map_limit();
    let map = map_of(ctx);
    let mut m = map.lock();
    // 4.
    if matches!(advice, MADV_DONTNEED | MADV_FREE | MADV_COLD | MADV_PAGEOUT)
        && m.locked_pages_in(addr, end) > 0
    {
        return Err(Errno::EINVAL);
    }
    // 5. The marking advices.
    if matches!(
        advice,
        MADV_DONTFORK | MADV_DOFORK | MADV_DONTDUMP | MADV_DODUMP
    ) {
        if m.over_count(0, Some((addr, end)), map_limit) {
            return Err(Errno::ENOMEM);
        }
        let answer = ctx.space.advise(addr, len, advice);
        match answer {
            Ok(()) => {}
            Err(e) if e == Errno::ENOMEM => {}
            Err(e) => return Err(e),
        }
        m.update(addr, end, |r| match advice {
            MADV_DONTFORK => r.dont_fork = true,
            MADV_DOFORK => r.dont_fork = false,
            MADV_DONTDUMP => r.dont_dump = true,
            _ => r.dont_dump = false,
        });
        return answer.map(|()| 0);
    }
    drop(m);
    // 6. The populates.
    if matches!(advice, MADV_POPULATE_READ | MADV_POPULATE_WRITE) {
        populate(ctx, addr, len, advice == MADV_POPULATE_WRITE)?;
        return Ok(0);
    }
    // 7. Every other advice, as the switcher serves it.
    ctx.space.advise(addr, len, advice)?;
    Ok(0)
}

/// `mincore`: the sentry's checks, then the guest kernel's answer at the enter; where the call is
/// not carried, every page of a mapped range reads resident, written 4,096 pages at a time.
pub fn mincore(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    let len = ctx.arg(1);
    let vec = ctx.arg(2);
    if !aligned(addr) {
        return Err(Errno::EINVAL);
    }
    let len = page_up(len).ok_or(Errno::ENOMEM)?;
    let end = addr.checked_add(len).ok_or(Errno::ENOMEM)?;
    if end > USER_TOP {
        return Err(Errno::ENOMEM);
    }
    let pages = len / PAGE;
    if vec.checked_add(pages).is_none_or(|e| e > USER_TOP) {
        return Err(Errno::EFAULT);
    }
    if pages == 0 {
        return Ok(0);
    }
    let hole = map_of(ctx).lock().first_hole(addr, end);
    if hole.is_some() {
        return Err(Errno::ENOMEM);
    }
    // Only the guest kernel knows which pages are resident; where the call stays in the sentry,
    // every page reads resident.
    if crate::io::carry::mincore(ctx, addr, ctx.arg(1), vec) {
        return Ok(0);
    }
    let ones = vec![1u8; pages.min(4096) as usize];
    let mut done = 0;
    while done < pages {
        let n = (pages - done).min(4096);
        ctx.space.write(vec + done, &ones[..n as usize])?;
        done += n;
    }
    Ok(0)
}

/// `msync`: only `MS_SYNC` writes, one data sync of each file a shared mapping that may write
/// maps in the range.
pub fn msync(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    let len = ctx.arg(1);
    let flags = ctx.arg_u32(2);
    if !aligned(addr)
        || flags & !(MS_ASYNC | MS_INVALIDATE | MS_SYNC) != 0
        || (flags & MS_ASYNC != 0 && flags & MS_SYNC != 0)
    {
        return Err(Errno::EINVAL);
    }
    let len = len.wrapping_add(PAGE - 1) & !(PAGE - 1);
    let end = addr.checked_add(len).ok_or(Errno::ENOMEM)?;
    if len == 0 {
        return Ok(0);
    }
    let (hole, files) = {
        let map = map_of(ctx);
        let m = map.lock();
        if flags & MS_INVALIDATE != 0 && m.locked_pages_in(addr, end) > 0 {
            return Err(Errno::EBUSY);
        }
        let hole = m.first_hole(addr, end).is_some();
        if hole && flags & MS_SYNC == 0 {
            return Err(Errno::ENOMEM);
        }
        let mut files: Vec<Arc<MapFile>> = Vec::new();
        if flags & MS_SYNC != 0 {
            for r in m.overlapping(addr, end) {
                if let Backing::File(f) = &r.backing
                    && r.shared
                    && r.may_write
                    && !files
                        .iter()
                        .any(|g| Arc::ptr_eq(g.fd.number(), f.fd.number()))
                {
                    files.push(Arc::clone(f));
                }
            }
        }
        (hole, files)
    };
    for f in &files {
        ctx.kernel.host().sync_data(f.fd.raw())?;
    }
    if hole {
        return Err(Errno::ENOMEM);
    }
    Ok(0)
}

/// The range of an `mlock` or `munlock`, rounded out to pages with the kernel's wrapping
/// arithmetic: the start, the length, and whether the end overflows.
fn lock_range(addr: u64, len: u64) -> (u64, u64, bool) {
    let start = page_down(addr);
    let len = len.wrapping_add(addr & (PAGE - 1)).wrapping_add(PAGE - 1) & !(PAGE - 1);
    (start, len, start.checked_add(len).is_none())
}

/// `mlock`.
pub fn mlock(ctx: &mut ThreadContext) -> SysResult<u64> {
    lock(ctx, ctx.arg(0), ctx.arg(1), 0)
}

/// `mlock2`.
pub fn mlock2(ctx: &mut ThreadContext) -> SysResult<u64> {
    let flags = ctx.arg_u32(2);
    if flags & !MLOCK_ONFAULT != 0 {
        return Err(Errno::EINVAL);
    }
    lock(ctx, ctx.arg(0), ctx.arg(1), flags)
}

fn lock(ctx: &mut ThreadContext, addr: u64, len: u64, flags: u32) -> SysResult<u64> {
    let limits = MemLimits::of(ctx);
    if !limits.may_lock() {
        return Err(Errno::EPERM);
    }
    let (start, len, overflows) = lock_range(addr, len);
    let map_limit = ctx.kernel.mm.map_limit();
    let map = map_of(ctx);
    let mut m = map.lock();
    let end = start.wrapping_add(len);
    let already = if overflows {
        0
    } else {
        m.locked_pages_in(start, end)
    };
    let total = m.locked_pages() + len / PAGE - already;
    if !limits.room_holds(total) {
        return Err(Errno::ENOMEM);
    }
    if overflows {
        return Err(Errno::EINVAL);
    }
    if len == 0 {
        return Ok(0);
    }
    if m.over_count(0, Some((start, end)), map_limit) {
        return Err(Errno::ENOMEM);
    }
    if m.first_hole(start, end).is_some() {
        return Err(Errno::ENOMEM);
    }
    m.update(start, end, |r| r.locked = true);
    if flags & MLOCK_ONFAULT == 0 && m.overlapping(start, end).any(|r| r.prot & PROT_READ == 0) {
        return Err(Errno::ENOMEM);
    }
    Ok(0)
}

/// `munlock`.
pub fn munlock(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (start, len, overflows) = lock_range(ctx.arg(0), ctx.arg(1));
    if overflows {
        return Err(Errno::EINVAL);
    }
    if len == 0 {
        return Ok(0);
    }
    let end = start + len;
    let map_limit = ctx.kernel.mm.map_limit();
    let map = map_of(ctx);
    let mut m = map.lock();
    if m.over_count(0, Some((start, end)), map_limit) {
        return Err(Errno::ENOMEM);
    }
    if m.first_hole(start, end).is_some() {
        return Err(Errno::ENOMEM);
    }
    m.update(start, end, |r| r.locked = false);
    Ok(0)
}

/// `mlockall`.
pub fn mlockall(ctx: &mut ThreadContext) -> SysResult<u64> {
    let flags = ctx.arg_u32(0);
    if flags == 0 || flags & !(MCL_CURRENT | MCL_FUTURE | MCL_ONFAULT) != 0 || flags == MCL_ONFAULT
    {
        return Err(Errno::EINVAL);
    }
    let limits = MemLimits::of(ctx);
    if !limits.may_lock() {
        return Err(Errno::EPERM);
    }
    let map = map_of(ctx);
    let mut m = map.lock();
    if flags & MCL_CURRENT != 0 && !limits.room_holds(m.mapped() / PAGE) {
        return Err(Errno::ENOMEM);
    }
    m.mcl_future = flags & MCL_FUTURE != 0;
    if flags & MCL_CURRENT != 0 {
        m.update(0, USER_TOP, |r| r.locked = true);
    }
    Ok(0)
}

/// `munlockall`.
pub fn munlockall(ctx: &mut ThreadContext) -> SysResult<u64> {
    let map = map_of(ctx);
    let mut m = map.lock();
    m.mcl_future = false;
    m.update(0, USER_TOP, |r| r.locked = false);
    Ok(0)
}

/// `membarrier`.
pub fn membarrier(ctx: &mut ThreadContext) -> SysResult<u64> {
    let cmd = ctx.arg_u32(0);
    let flags = ctx.arg_u32(1);
    if flags != 0 {
        return Err(Errno::EINVAL);
    }
    let map = map_of(ctx);
    match cmd {
        MEMBARRIER_QUERY => Ok(0),
        MEMBARRIER_REGISTER_GLOBAL_EXPEDITED | MEMBARRIER_REGISTER_PRIVATE_EXPEDITED => {
            map.lock().membarrier |= cmd;
            Ok(0)
        }
        MEMBARRIER_GET_REGISTRATIONS => Ok(u64::from(map.lock().membarrier)),
        MEMBARRIER_GLOBAL | MEMBARRIER_GLOBAL_EXPEDITED => {
            ctx.kernel.host().membarrier_global()?;
            Ok(0)
        }
        MEMBARRIER_PRIVATE_EXPEDITED => {
            if map.lock().membarrier & MEMBARRIER_REGISTER_PRIVATE_EXPEDITED == 0 {
                return Err(Errno::EPERM);
            }
            ctx.kernel.host().membarrier_global()?;
            Ok(0)
        }
        _ => Err(Errno::EINVAL),
    }
}

#[cfg(test)]
#[path = "calls.test.rs"]
mod tests;
