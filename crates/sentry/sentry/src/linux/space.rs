//! The Linux address space: a space descriptor of the switcher, a serial unique over the
//! sentry's life, the vDSO text, and the first descriptor of the space, whose record's address
//! is the key of the space's private futexes. Every enter comes through the calling thread's
//! page, which each sentry thread maps through the spare space.

use std::cell::{Cell, RefCell};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use agentrun_aspace_sys::abi::{
    Iovec, MAP_ANONYMOUS, MAP_FIXED, MAP_NORESERVE, MAP_POPULATE, MAP_SHARED, MREMAP_MAY_MOVE,
    Madvise, Map, Mremap, Prot, Unmap,
};
use agentrun_aspace_sys::device::{self, PageMapping, Via};
use agentrun_aspace_sys::page::{CALL_DONE, CALL_NOT_RUN, offsets};
use agentrun_aspace_sys::request::{ENTER_CALL, ENTER_FPU};
use agentrun_aspace_sys::{ExitReason, FaultCode};
use agentrun_sentry_kernel::fs::{SpaceFs, Stat};
use agentrun_sentry_kernel::futex::{AtomicOp, SpaceFutex};
use agentrun_sentry_kernel::io::{Received, SpaceIo};
use agentrun_sentry_kernel::mm::{SpaceMap, SpaceMm};
use agentrun_sentry_kernel::platform::numbers::{NumberPages, SlotPage};
use agentrun_sentry_kernel::platform::{
    Errno, Exit, FrameFpu, Naming, Numbers, Regs, Space, SpaceCore, SysResult,
};
use parking_lot::Mutex;

use super::results::Pending;
use super::sys::{RESOLVE_NO_XDEV, with_cpath};

/// Serials of spaces: no two spaces of the sentry's life share one.
static SERIAL: AtomicU64 = AtomicU64::new(1);

/// The bound serial of a thread whose bound space is the spare or none: no space takes it, since
/// serials start at 1.
pub const SPARE_BOUND: u64 = 0;

/// What every space shares with the host: the spare space and the sentry's text.
#[derive(Debug)]
pub struct Shared {
    /// The spare space: no vDSO, nothing mapped.
    pub spare: OwnedFd,
    /// The text range `ATTACH` names; `None` refuses every enter.
    pub text: Option<(u64, u64)>,
    /// Host thread ID to the address of its page, for the watchdog's reads.
    pub pages: Mutex<Vec<(i32, usize)>>,
    /// The directories of the binds of one file: a lookup from one drops `RESOLVE_NO_XDEV`,
    /// because the one name below it is a mount.
    pub file_dirs: Vec<i32>,
}

impl Shared {
    /// The resolve flags of a lookup from `dir`: a directory of a bind of one file drops
    /// `RESOLVE_NO_XDEV`.
    pub fn scope(&self, dir: i32, resolve: u64) -> u64 {
        if self.file_dirs.contains(&dir) {
            resolve & !RESOLVE_NO_XDEV
        } else {
            resolve
        }
    }
}

/// The first descriptor's record of a space. It sits on two cache lines of its own (the
/// adjacent-line prefetcher moves lines in pairs): every served call of the space reads it.
#[derive(Debug)]
#[repr(align(128))]
pub struct Record {
    fd: OwnedFd,
    serial: u64,
    vdso: u64,
    /// The space's waiter table, mapped and declared at the first futex call; a failure is kept
    /// (none: every wake exits).
    waiters: std::sync::OnceLock<Option<PageMapping>>,
    /// The space's pages of numbers, their first page mapped at the first ask; a failure is kept
    /// (none: every file call exits).
    numbers: std::sync::OnceLock<Option<Arc<LinuxNumbers>>>,
}

/// A page of numbers mapped from a space descriptor: 512 slots of 64 bits.
#[derive(Debug)]
struct NumbersPage(PageMapping);

impl SlotPage for NumbersPage {
    fn slot(&self, i: usize) -> Option<&AtomicU64> {
        self.0.word64(i.checked_mul(8)?)
    }
}

/// The pages of numbers of a Linux space. The first descriptor's record keeps them; a table that
/// took them keeps them too, and sees the space's end by the record's.
#[derive(Debug)]
pub struct LinuxNumbers {
    pages: NumberPages<NumbersPage>,
    record: Weak<Record>,
}

impl Numbers for LinuxNumbers {
    fn name_file(&self, fd: i32, real: i32) -> Naming {
        self.pages.name_file(fd, real)
    }

    fn name_sink(&self, fd: i32) -> Naming {
        self.pages.name_sink(fd)
    }

    fn clear(&self, fd: i32) {
        self.pages.clear(fd);
    }

    fn more(&self, fd: i32) -> bool {
        let Some(record) = self.record.upgrade() else {
            return false;
        };
        self.pages.more(fd, |k| {
            PageMapping::numbers_page(record.fd.as_fd(), k)
                .ok()
                .map(NumbersPage)
        })
    }

    fn ended(&self) -> bool {
        self.record.strong_count() == 0
    }
}

/// One handle of a Linux address space, on two cache lines of its own: a served call reads it
/// and no other object shares its lines.
#[derive(Debug)]
#[repr(align(128))]
pub struct LinuxSpace {
    first: Arc<Record>,
    /// A handle of its own, for a thread's clone; else the first descriptor serves.
    own: Option<OwnedFd>,
    shared: Arc<Shared>,
}

/// The calling thread's state: its page, the call whose argument copies page 1 holds, and the
/// FPU part of a frame waiting for the next enter. Its mutable state is in cells: no `&mut` of
/// it is ever taken, since the thread reaches it through a shared pointer. Two cache lines of
/// its own.
#[repr(align(128))]
struct ThreadPage {
    mapping: PageMapping,
    /// The call and the space of the system call exit whose argument copies page 1 holds; none
    /// once they were dropped or another exit came.
    copies: Cell<Option<(u64, u64)>>,
    /// The FPU part of a signal frame left for the next enter of the space of this serial.
    fpu: Cell<Option<(FrameFpu, u64)>>,
}

thread_local! {
    /// The calling thread's page, boxed so that it never moves; touched only at its attach and
    /// when the thread forgets it.
    static PAGE: RefCell<Option<Box<ThreadPage>>> = const { RefCell::new(None) };
    /// The page `PAGE` holds, or null before the attach: every platform call reads this.
    static OWN: Cell<*const ThreadPage> = const { Cell::new(std::ptr::null()) };
    /// The serial of the space the thread bound last; [`SPARE_BOUND`] for the spare or none.
    static BOUND: Cell<u64> = const { Cell::new(SPARE_BOUND) };
    /// The thread's results that land at its next enter.
    static RESULTS: Cell<Pending> = const { Cell::new(Pending::NONE) };
}

/// The calling thread's page, or none before its attach.
#[allow(unsafe_code)]
#[inline(always)]
fn own_page<'a>() -> Option<&'a ThreadPage> {
    // SAFETY: `OWN` is null or the address of the box `PAGE` holds. The box never moves; only
    // this thread reads `OWN`; only `forget_thread` drops the box, and it nulls `OWN` first; no
    // platform method keeps the reference beyond its call, and none reached from one calls
    // `forget_thread`. The page's mutable state is in cells, so the shared reference is the only
    // kind ever made.
    unsafe { OWN.get().as_ref() }
}

/// Makes the calling thread's page, keeps it in `PAGE` and names it in `OWN`.
#[allow(unsafe_code)]
#[cold]
#[inline(never)]
fn attach_own<'a>(shared: &Shared) -> SysResult<&'a ThreadPage> {
    let page = Box::new(attach(shared)?);
    // The pointer is taken from the box where it rests in `PAGE`, after the move into it, never
    // from the box before the move.
    let ptr: *const ThreadPage = PAGE.with(|cell| {
        let mut held = cell.borrow_mut();
        let page = held.insert(page);
        &raw const **page
    });
    OWN.set(ptr);
    // SAFETY: `ptr` was derived from the box in its final place, `PAGE` of this thread, and
    // nothing moves or retags that box afterwards: `PAGE` is touched again only by
    // `forget_thread`, which nulls `OWN` before it drops the box. So the page at `ptr` lives and
    // stays put until `forget_thread`, which this call's caller does not reach while it holds the
    // reference. Only shared references to the page are made (its mutable state is in cells).
    Ok(unsafe { &*ptr })
}

/// Whether the calling thread's path requests go through its page: it has bound a space. A path
/// request names no address space, so any bound space serves it.
#[inline]
pub fn by_page() -> bool {
    BOUND.get() != SPARE_BOUND
}

impl LinuxSpace {
    /// Runs `read` on the copy of `addr` the last exit of this space made, of the kind asked,
    /// where it lies in page 1: no buffer is built.
    #[inline]
    fn with_copy(
        &self,
        addr: u64,
        string: bool,
        want: usize,
        read: impl FnOnce(&PageMapping, usize, usize) -> bool,
    ) -> bool {
        let Some(page) = own_page() else {
            return false;
        };
        let Some((nr, serial)) = page.copies.get() else {
            return false;
        };
        if serial != self.first.serial {
            return false;
        }
        match super::copies::lookup(&page.mapping, nr, addr, string, want) {
            Some((off, len)) => read(&page.mapping, off, len),
            None => false,
        }
    }

    /// A space of a new descriptor `CREATE` answered.
    pub fn new(fd: OwnedFd, vdso: u64, shared: Arc<Shared>) -> LinuxSpace {
        LinuxSpace {
            first: Arc::new(Record {
                fd,
                serial: SERIAL.fetch_add(1, Ordering::Relaxed),
                waiters: std::sync::OnceLock::new(),
                numbers: std::sync::OnceLock::new(),
                vdso,
            }),
            own: None,
            shared,
        }
    }

    fn fd(&self) -> BorrowedFd<'_> {
        self.own.as_ref().unwrap_or(&self.first.fd).as_fd()
    }

    /// The route of a request: through the page when the calling thread's bound space is this
    /// one, else the ioctl on this space's descriptor.
    #[inline]
    fn via(&self) -> Via<'_> {
        if BOUND.get() == self.first.serial {
            Via::Page
        } else {
            Via::Ioctl(self.fd())
        }
    }

    /// The route of a read and of an atomic step, which always take the ioctl.
    #[inline]
    fn by_ioctl(&self) -> Via<'_> {
        Via::Ioctl(self.fd())
    }

    /// The resolve flags of a lookup from `dir`.
    fn scope(&self, dir: i32, resolve: u64) -> u64 {
        self.shared.scope(dir, resolve)
    }

    /// `PATH_STATX` of `path` below `dir`: through the page when the thread has bound a space,
    /// else the ioctl on this space's descriptor.
    fn path_statx(&self, dir: i32, path: &[u8], resolve: u64, follow: bool) -> SysResult<Stat> {
        let flags = if follow {
            0
        } else {
            libc::AT_SYMLINK_NOFOLLOW as u32
        };
        let resolve = self.scope(dir, resolve);
        with_cpath(path, |c| {
            let mut statx = [0u8; 256];
            let via = if by_page() {
                Via::Page
            } else {
                Via::Ioctl(self.fd())
            };
            device::path_statx(via, dir, c, flags, resolve, 0x7ff, &mut statx)?;
            Ok(super::host::stat_of_statx(&statx))
        })
    }

    /// Writes the calling thread's waiting results now, before another request: one load decides
    /// the common case of none. A failed write answers `EFAULT`.
    #[inline]
    fn flush(&self) -> SysResult<()> {
        if RESULTS.get().count == 0 {
            return Ok(());
        }
        self.flush_waiting()
    }

    #[cold]
    #[inline(never)]
    fn flush_waiting(&self) -> SysResult<()> {
        let Some(page) = own_page() else {
            return Ok(());
        };
        let mut results = RESULTS.get();
        let mine = results.serial == self.first.serial;
        let waiting = super::results::waiting(&page.mapping, &results);
        super::results::clear(&page.mapping, &mut results);
        RESULTS.set(results);
        if !mine {
            return Ok(());
        }
        for (addr, bytes) in waiting? {
            device::write(self.via(), addr, &bytes).map_err(|_| Errno::EFAULT)?;
        }
        Ok(())
    }
}

/// The calling thread's page, made at its first enter: `ATTACH` with the sentry's text on the
/// spare space (an `EBUSY` means the pages exist), then the 8 KiB mapping.
fn attach(shared: &Shared) -> SysResult<ThreadPage> {
    let (start, end) = shared.text.ok_or(Errno::EPERM)?;
    match device::attach(shared.spare.as_fd(), start, end) {
        Ok(()) => {}
        Err(e) if e == Errno::EBUSY => {}
        Err(e) => return Err(e),
    }
    let mapping = PageMapping::thread_pages(shared.spare.as_fd())?;
    // The argument copies the switcher makes at each exit, by the sentry's table.
    if !super::copies::write_table(&mapping) {
        return Err(Errno::EIO);
    }
    shared
        .pages
        .lock()
        .push((super::sys::gettid(), mapping.as_ptr().as_ptr() as usize));
    Ok(ThreadPage {
        mapping,
        copies: Cell::new(None),
        fpu: Cell::new(None),
    })
}

/// A thread whose tenant thread ended binds the spare space and records no bound space: the
/// spare holds no application memory.
pub fn release_thread(shared: &Shared) -> SysResult<()> {
    if let Some(page) = own_page() {
        let mut results = RESULTS.get();
        super::results::clear(&page.mapping, &mut results);
        RESULTS.set(results);
        super::answers::reset(&page.mapping);
        super::copies::drop_all(&page.mapping);
        page.copies.set(None);
        take_fpu_op(page);
        device::bind(shared.spare.as_fd())?;
        BOUND.set(SPARE_BOUND);
    }
    Ok(())
}

/// The calling thread's page goes with the thread: the registry forgets it first, then the
/// thread's pointer, then the page.
pub fn forget_thread(shared: &Shared) {
    let tid = super::sys::gettid();
    shared.pages.lock().retain(|&(t, _)| t != tid);
    BOUND.set(SPARE_BOUND);
    RESULTS.set(Pending::NONE);
    OWN.set(std::ptr::null());
    PAGE.with(|p| drop(p.borrow_mut().take()));
}

/// Takes back the FPU part of a frame that no enter made: the page's operation becomes 0.
fn take_fpu_op(page: &ThreadPage) -> Option<FrameFpu> {
    let (op, _) = page.fpu.take()?;
    if let Some(w) = page.mapping.word32(offsets::FPU_OP) {
        w.store(0, Ordering::Relaxed);
    }
    Some(op)
}

/// The words of page 0 an exit reads: the 20 registers, the reason (low half) and code (high
/// half) as one word, the address and the error.
const HEAD_WORDS: usize = 23;
/// The word of the exit's reason and code.
const EXIT_WORD: usize = 20;
/// The word of `rax` in the register file.
const RAX_WORD: usize = 10;

const _: () = {
    assert!(offsets::REGS == 0);
    assert!(offsets::EXIT_REASON == 8 * EXIT_WORD);
    assert!(offsets::EXIT_CODE == 8 * EXIT_WORD + 4);
    assert!(offsets::EXIT_ADDR == 8 * (EXIT_WORD + 1));
    assert!(offsets::EXIT_ERROR == 8 * (EXIT_WORD + 2));
    assert!(cfg!(target_endian = "little"));
};

#[inline(always)]
fn store_regs(head: &[AtomicU64; HEAD_WORDS], regs: &Regs) {
    regs.store(|i, w| head[i].store(w, Ordering::Relaxed));
}

#[inline(always)]
fn load_regs(head: &[AtomicU64; HEAD_WORDS], regs: &mut Regs) {
    regs.load(|i| head[i].load(Ordering::Relaxed));
}

/// Whether an address is canonical in a 48-bit address space.
pub fn canonical(addr: u64) -> bool {
    super::cpu::canonical(addr)
}

/// The exit the page holds after an enter that answered 0.
#[inline(always)]
fn exit_of_page(page: &ThreadPage, regs: &mut Regs, serial: u64) -> SysResult<Exit> {
    let head = page.mapping.head_words::<HEAD_WORDS>();
    let gs = super::cpu::gs_base();
    load_regs(head, regs);
    regs.gsbase = gs;
    let exit = head[EXIT_WORD].load(Ordering::Relaxed);
    let (reason, code) = (exit as u32, (exit >> 32) as u32);
    match ExitReason::from_raw(reason) {
        Some(ExitReason::Syscall) => {
            page.copies.set(Some((u64::from(code), serial)));
            Ok(Exit::Syscall {
                nr: u64::from(code),
            })
        }
        Some(ExitReason::Fault) => {
            let f = FaultCode::decode(code);
            Ok(Exit::Fault {
                signo: f.signo,
                code: f.si_code,
                trap: f.trap,
                addr: head[EXIT_WORD + 1].load(Ordering::Relaxed),
                error: head[EXIT_WORD + 2].load(Ordering::Relaxed),
            })
        }
        Some(ExitReason::Signal) => Ok(Exit::Signal),
        Some(ExitReason::Kick) => Ok(Exit::Kick),
        None => Err(Errno::EIO),
    }
}

/// Every answer of the enter but 0: a result that could not land (the call answers `EFAULT`,
/// and the thread enters once more), the FPU operation's or the armed call's failure, or an
/// error.
#[cold]
#[inline(never)]
fn other_answer(page: &ThreadPage, regs: &mut Regs, serial: u64, raw: i64) -> SysResult<Exit> {
    let mut raw = raw;
    if raw == -i64::from(Errno::EFAULT.0) && RESULTS.get().count > 0 {
        let mut results = RESULTS.get();
        super::results::clear(&page.mapping, &mut results);
        page.mapping.head_words::<HEAD_WORDS>()[RAX_WORD]
            .store((-i64::from(Errno::EFAULT.0)) as u64, Ordering::Relaxed);
        raw = device::enter_raw();
    }
    RESULTS.set(Pending::NONE);
    // The switcher made the FPU part (or left it in the page and answered `ENTER_FPU`).
    page.fpu.set(None);
    let m = &page.mapping;
    match raw {
        0 => exit_of_page(page, regs, serial),
        ENTER_FPU => Ok(Exit::FrameFailed),
        ENTER_CALL => {
            let state = m.word32(offsets::CALL_STATE).ok_or(Errno::EIO)?;
            let was = state.swap(0, Ordering::Relaxed);
            if was == CALL_NOT_RUN {
                return Ok(Exit::CallNotRun);
            }
            let result = m
                .word64(offsets::CALL_RESULT)
                .ok_or(Errno::EIO)?
                .load(Ordering::Relaxed) as i64;
            Ok(if result >= 0 {
                Exit::CallShort {
                    count: result as u64,
                }
            } else {
                Exit::CallFailed {
                    errno: (-result) as i32,
                }
            })
        }
        r if (-4095..0).contains(&r) => Err(Errno(-r as i32)),
        _ => Err(Errno::EIO),
    }
}

impl SpaceCore for LinuxSpace {
    fn enter(&self, regs: &mut Regs) -> SysResult<Exit> {
        let serial = self.first.serial;
        let page = match own_page() {
            Some(page) => page,
            None => attach_own(&self.shared)?,
        };
        if BOUND.get() != serial {
            device::bind(self.fd())?;
            BOUND.set(serial);
        }
        // The GS base the CPU holds is canonical, so only another one is checked.
        if !super::cpu::set_gs_base(regs.gsbase) {
            return Err(Errno::EINVAL);
        }
        // Results of another space never land here, nor its FPU part of a frame.
        let mut results = RESULTS.get();
        if results.count > 0 && results.serial != serial {
            super::results::clear(&page.mapping, &mut results);
            RESULTS.set(results);
        }
        if page.fpu.get().is_some_and(|(_, s)| s != serial) {
            take_fpu_op(page);
        }
        store_regs(page.mapping.head_words::<HEAD_WORDS>(), regs);
        page.copies.set(None);
        let raw = device::enter_raw();
        if raw != 0 {
            return other_answer(page, regs, serial, raw);
        }
        RESULTS.set(Pending::NONE);
        page.fpu.set(None);
        exit_of_page(page, regs, serial)
    }

    fn answers(&self, on: bool) -> bool {
        own_page().is_some_and(|page| super::answers::enable(&page.mapping, on))
    }

    fn answered(&self) -> u64 {
        own_page()
            .and_then(|page| page.mapping.word64(offsets::ANSWERED))
            .map_or(0, |w| w.load(Ordering::Relaxed))
    }

    fn numbers(&self) -> Option<Arc<dyn Numbers>> {
        let pages = self.first.numbers.get_or_init(|| {
            let first = PageMapping::numbers_page(self.first.fd.as_fd(), 0).ok()?;
            Some(Arc::new(LinuxNumbers {
                pages: NumberPages::new(NumbersPage(first)),
                record: Arc::downgrade(&self.first),
            }))
        });
        pages.as_ref().map(|p| Arc::clone(p) as Arc<dyn Numbers>)
    }

    fn publish(&self, nr: u64, answer: Option<agentrun_sentry_kernel::platform::Answer>) -> bool {
        own_page().is_some_and(|page| super::answers::publish(&page.mapping, nr, answer))
    }

    fn arm_call(&self, nr: u32, args: [u64; 6], pass: u32, least: u64) -> bool {
        let Some(page) = own_page() else {
            return false;
        };
        // No call joins results that wait for the same enter.
        if RESULTS.get().count > 0 {
            return false;
        }
        super::carried::arm(&page.mapping, nr, args, pass, least)
    }

    fn call_done(&self) -> Option<SysResult<u64>> {
        let page = own_page()?;
        let state = page.mapping.word32(offsets::CALL_STATE)?;
        if state.load(Ordering::Acquire) != CALL_DONE {
            return None;
        }
        state.store(0, Ordering::Relaxed);
        let result = page
            .mapping
            .word64(offsets::CALL_RESULT)?
            .load(Ordering::Relaxed) as i64;
        Some(if (-4095..0).contains(&result) {
            Err(Errno(-result as i32))
        } else {
            Ok(result as u64)
        })
    }

    fn cancel_call(&self) {
        if let Some(page) = own_page()
            && let Some(state) = page.mapping.word32(offsets::CALL_STATE)
        {
            state.store(0, Ordering::Relaxed);
        }
    }

    #[allow(unsafe_code)]
    fn defer_write(&self, addr: u64, bytes: &[u8]) -> bool {
        let Some(page) = own_page() else {
            return false;
        };
        let mut results = RESULTS.get();
        // SAFETY: the page is this thread's own (named by its thread-local pointer); only this
        // thread writes the results' room of its page 1, and no enter runs during the call; the
        // threads that look at another's page read words of page 0 only.
        let kept = unsafe {
            super::results::defer(&page.mapping, &mut results, self.first.serial, addr, bytes)
        };
        if kept {
            RESULTS.set(results);
        }
        kept
    }

    fn flush_writes(&self) -> SysResult<()> {
        self.flush()
    }

    fn defer_fpu(&self, op: FrameFpu) -> bool {
        use agentrun_aspace_sys::page::{FPU_INIT, FPU_RESTORE, FPU_SAVE};
        let Some(page) = own_page() else {
            return false;
        };
        // One operation waits at most, and never beside an armed call.
        if page.fpu.get().is_some()
            || page
                .mapping
                .word32(offsets::CALL_STATE)
                .is_none_or(|w| w.load(Ordering::Relaxed) != 0)
        {
            return false;
        }
        let (code, size, addr) = match op {
            FrameFpu::Save { addr, size } => {
                let Ok(size) = u32::try_from(size) else {
                    return false;
                };
                (FPU_SAVE, size, addr)
            }
            FrameFpu::Restore { addr } => (FPU_RESTORE, 0, addr),
            FrameFpu::Init => (FPU_INIT, 0, 0),
        };
        let m = &page.mapping;
        let (Some(o), Some(sz), Some(a)) = (
            m.word32(offsets::FPU_OP),
            m.word32(offsets::FPU_SIZE),
            m.word64(offsets::FPU_ADDR),
        ) else {
            return false;
        };
        sz.store(size, Ordering::Relaxed);
        a.store(addr, Ordering::Relaxed);
        o.store(code, Ordering::Release);
        page.fpu.set(Some((op, self.first.serial)));
        true
    }

    fn take_fpu(&self) -> Option<FrameFpu> {
        take_fpu_op(own_page()?)
    }

    fn drop_copied(&self) {
        if let Some(page) = own_page() {
            page.copies.set(None);
            super::copies::drop_all(&page.mapping);
        }
    }

    fn copied_bytes(&self, addr: u64, buf: &mut [u8]) -> bool {
        let want = buf.len();
        self.with_copy(addr, false, want, |m, off, len| {
            len >= want && super::copies::read(m, off, buf)
        })
    }

    fn copied_string(&self, addr: u64, out: &mut Vec<u8>) -> bool {
        out.clear();
        self.with_copy(addr, true, 0, |m, off, len| {
            super::copies::append(m, off, len, out)
        })
    }

    fn kick(&self, tid: i32) -> SysResult<()> {
        device::kick(self.fd(), tid)
    }

    fn read(&self, addr: u64, buf: &mut [u8]) -> SysResult<()> {
        self.flush()?;
        device::read(self.by_ioctl(), addr, buf)
    }

    fn write(&self, addr: u64, buf: &[u8]) -> SysResult<()> {
        self.flush()?;
        device::write(self.via(), addr, buf)
    }

    fn stat(&self) -> SysResult<(u64, u64)> {
        let s = device::stat(self.fd())?;
        Ok((s.resident, s.swapped))
    }

    fn counts(&self) -> SysResult<agentrun_sentry_kernel::platform::SpaceCounts> {
        let s = device::stat(self.fd())?;
        Ok(agentrun_sentry_kernel::platform::SpaceCounts {
            resident: s.resident,
            swapped: s.swapped,
            anon: s.resident_anon,
            file: s.resident_file,
            shmem: s.resident_shmem,
            page_table_bytes: s.page_table_bytes,
        })
    }

    fn id(&self) -> usize {
        Arc::as_ptr(&self.first) as usize
    }
}

impl SpaceMm for LinuxSpace {
    fn map(&self, req: &SpaceMap) -> SysResult<()> {
        self.flush()?;
        let mut flags = MAP_FIXED;
        if req.fd.is_none() {
            flags |= MAP_ANONYMOUS;
        }
        if req.shared {
            flags |= MAP_SHARED;
        }
        if req.noreserve {
            flags |= MAP_NORESERVE;
        }
        if req.populate {
            flags |= MAP_POPULATE;
        }
        let mut arg = Map {
            addr: req.addr,
            length: req.len,
            offset: req.offset,
            prot: req.prot,
            flags,
            fd: req.fd.unwrap_or(-1),
            pad: 0,
        };
        device::map(self.via(), &mut arg)
    }

    fn unmap(&self, addr: u64, len: u64) -> SysResult<()> {
        self.flush()?;
        device::unmap(self.via(), Unmap { addr, length: len })
    }

    fn protect(&self, addr: u64, len: u64, prot: u32) -> SysResult<()> {
        self.flush()?;
        device::protect(
            self.via(),
            Prot {
                addr,
                length: len,
                prot,
                pad: 0,
            },
        )
    }

    fn advise(&self, addr: u64, len: u64, advice: i32) -> SysResult<()> {
        self.flush()?;
        device::madvise(
            self.via(),
            Madvise {
                addr,
                length: len,
                advice,
                pad: 0,
            },
        )
    }

    fn remap(&self, old: u64, old_len: u64, new_addr: Option<u64>, new_len: u64) -> SysResult<()> {
        self.flush()?;
        device::mremap(
            self.via(),
            Mremap {
                old_addr: old,
                old_length: old_len,
                new_addr: new_addr.unwrap_or(0),
                new_length: new_len,
                flags: if new_addr.is_some() {
                    MREMAP_MAY_MOVE
                } else {
                    0
                },
                pad: 0,
            },
        )
    }

    fn set_exe(&self, fd: i32) -> SysResult<()> {
        device::set_exe(self.fd(), fd)
    }

    fn fork(&self) -> SysResult<Arc<dyn Space>> {
        self.flush()?;
        let fd = device::clone_space(self.fd())?;
        let copy = LinuxSpace::new(fd, self.first.vdso, Arc::clone(&self.shared));
        Ok(Arc::new(copy))
    }

    fn handle(&self) -> SysResult<Arc<dyn Space>> {
        let fd = device::handle(self.fd()).map_err(|_| Errno::EAGAIN)?;
        Ok(Arc::new(LinuxSpace {
            first: Arc::clone(&self.first),
            own: Some(fd),
            shared: Arc::clone(&self.shared),
        }))
    }

    fn vdso(&self) -> u64 {
        self.first.vdso
    }
}

impl SpaceFs for LinuxSpace {
    fn path_stat(
        &self,
        dir: i32,
        path: &[u8],
        resolve: u64,
        follow: bool,
    ) -> Option<SysResult<Stat>> {
        if path.is_empty() {
            return None;
        }
        Some(self.path_statx(dir, path, resolve, follow))
    }

    fn path_access(
        &self,
        dir: i32,
        path: &[u8],
        mode: u32,
        resolve: u64,
    ) -> Option<SysResult<u32>> {
        let answer = self.path_access_kind(dir, path, mode, resolve)?;
        Some(answer.and_then(|(kind, denied)| match denied {
            Some(e) => Err(e),
            None => Ok(kind),
        }))
    }

    fn path_access_kind(
        &self,
        dir: i32,
        path: &[u8],
        mode: u32,
        resolve: u64,
    ) -> Option<SysResult<(u32, Option<Errno>)>> {
        if path.is_empty() || !by_page() {
            return None;
        }
        let resolve = self.scope(dir, resolve);
        Some(with_cpath(path, |c| {
            let (kind, denied) = device::path_access(Via::Page, dir, c, 0, resolve, mode)?;
            let denied = (denied != 0).then_some(Errno(denied as i32));
            Ok((kind & libc::S_IFMT, denied))
        }))
    }

    fn path_readlink(
        &self,
        dir: i32,
        path: &[u8],
        resolve: u64,
        buf: &mut [u8],
    ) -> Option<SysResult<usize>> {
        if path.is_empty() || !by_page() {
            return None;
        }
        let resolve = self.scope(dir, resolve);
        Some(with_cpath(path, |c| {
            device::path_readlink(Via::Page, dir, c, resolve, buf)
        }))
    }

    fn path_listxattr(
        &self,
        dir: i32,
        path: &[u8],
        resolve: u64,
        follow: bool,
        buf: &mut [u8],
    ) -> Option<SysResult<usize>> {
        if path.is_empty() || !by_page() {
            return None;
        }
        let flags = if follow {
            0
        } else {
            libc::AT_SYMLINK_NOFOLLOW as u32
        };
        let resolve = self.scope(dir, resolve);
        Some(with_cpath(path, |c| {
            device::path_listxattr(Via::Page, dir, c, flags, resolve, buf)
        }))
    }
}

/// The ranges a request describes on the stack: more go on the heap.
pub const FEW_IOVECS: usize = 4;

/// Runs `f` with `ranges` as the request's list: up to [`FEW_IOVECS`] on the stack, more on the
/// heap, in order.
#[inline]
pub fn with_iovecs<T>(ranges: &[(u64, u64)], f: impl FnOnce(&[Iovec]) -> T) -> T {
    if ranges.len() <= FEW_IOVECS {
        let mut list = [Iovec::default(); FEW_IOVECS];
        for (slot, &(addr, length)) in list.iter_mut().zip(ranges) {
            *slot = Iovec { addr, length };
        }
        return f(&list[..ranges.len()]);
    }
    let list: Vec<Iovec> = ranges
        .iter()
        .map(|&(addr, length)| Iovec { addr, length })
        .collect();
    f(&list)
}

impl SpaceIo for LinuxSpace {
    fn io(&self, op: u32, fd: i32, ranges: &[(u64, u64)], offset: u64) -> SysResult<u64> {
        self.flush()?;
        let offset = i64::try_from(offset).map_err(|_| Errno::EINVAL)?;
        with_iovecs(ranges, |list| {
            device::io_file(self.via(), op, fd, list, offset)
        })
    }

    fn net_send(
        &self,
        fd: i32,
        ranges: &[(u64, u64)],
        name: &[u8],
        control: &[u8],
        flags: i32,
    ) -> Option<SysResult<u64>> {
        if let Err(e) = self.flush() {
            return Some(Err(e));
        }
        Some(with_iovecs(ranges, |list| {
            device::sendmsg(self.via(), fd, list, name, control, flags as u32)
        }))
    }

    fn net_recv(
        &self,
        fd: i32,
        ranges: &[(u64, u64)],
        name: &mut [u8],
        control: &mut [u8],
        flags: i32,
    ) -> Option<SysResult<Received>> {
        if let Err(e) = self.flush() {
            return Some(Err(e));
        }
        Some(
            with_iovecs(ranges, |list| {
                device::recvmsg(self.via(), fd, list, name, control, flags as u32)
            })
            .map(|r| Received {
                bytes: r.bytes,
                name_len: r.name_len,
                control_len: r.control_len,
                msg_flags: r.msg_flags as i32,
            }),
        )
    }
}

impl SpaceFutex for LinuxSpace {
    fn futex_table(&self) -> bool {
        self.first
            .waiters
            .get_or_init(|| {
                let fd = self.first.fd.as_fd();
                let table = PageMapping::waiter_table(fd).ok()?;
                device::futex_table(fd).ok()?;
                Some(table)
            })
            .is_some()
    }

    fn futex_waiters(&self, addr: u64, delta: i32) {
        if let Some(Some(table)) = self.first.waiters.get()
            && let Some(w) = table.word32(4 * agentrun_aspace_sys::numbers::waiter_slot(addr))
        {
            w.fetch_add(delta as u32, Ordering::AcqRel);
        }
    }

    fn futex_atomic(&self, addr: u64, op: AtomicOp) -> SysResult<u32> {
        self.flush()?;
        let op = match op {
            AtomicOp::CompareExchange { expected, new } => {
                device::AtomicOp::CompareExchange { expected, new }
            }
            AtomicOp::Set(v) => device::AtomicOp::Set(v),
            AtomicOp::Add(v) => device::AtomicOp::Add(v),
            AtomicOp::Or(v) => device::AtomicOp::Or(v),
            AtomicOp::AndNot(v) => device::AtomicOp::AndNot(v),
            AtomicOp::Xor(v) => device::AtomicOp::Xor(v),
        };
        device::atomic(self.by_ioctl(), addr, op)
    }
}

/// The raw number of a space's descriptor, for a test of the record.
pub fn raw_fd(space: &LinuxSpace) -> i32 {
    space.fd().as_raw_fd()
}

#[cfg(test)]
#[path = "space.test.rs"]
mod tests;
