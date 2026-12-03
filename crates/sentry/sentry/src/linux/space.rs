//! The Linux address space: a space descriptor of the switcher, a serial unique over the
//! sentry's life, the vDSO text, and the first descriptor of the space, whose record's address
//! is the key of the space's private futexes. Every enter comes through the calling thread's
//! page, which each sentry thread maps through the spare space.

use std::cell::RefCell;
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
use agentrun_aspace_sys::{ExitReason, FaultCode, RegisterFile};
use agentrun_sentry_kernel::fs::SpaceFs;
use agentrun_sentry_kernel::futex::{AtomicOp, SpaceFutex};
use agentrun_sentry_kernel::io::SpaceIo;
use agentrun_sentry_kernel::mm::{SpaceMap, SpaceMm};
use agentrun_sentry_kernel::platform::numbers::{NumberPages, SlotPage};
use agentrun_sentry_kernel::platform::{
    Errno, Exit, Naming, Numbers, Regs, Space, SpaceCore, SysResult,
};
use parking_lot::Mutex;

/// Serials of spaces: no two spaces of the sentry's life share one.
static SERIAL: AtomicU64 = AtomicU64::new(1);

/// What every space shares with the host: the spare space and the sentry's text.
#[derive(Debug)]
pub struct Shared {
    /// The spare space: no vDSO, nothing mapped.
    pub spare: OwnedFd,
    pub spare_serial: u64,
    /// The text range `ATTACH` names; `None` refuses every enter.
    pub text: Option<(u64, u64)>,
    /// Host thread ID to the address of its page, for the watchdog's reads.
    pub pages: Mutex<Vec<(i32, usize)>>,
}

/// The first descriptor's record of a space.
#[derive(Debug)]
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

/// One handle of a Linux address space.
#[derive(Debug)]
pub struct LinuxSpace {
    first: Arc<Record>,
    /// A handle of its own, for a thread's clone; else the first descriptor serves.
    own: Option<OwnedFd>,
    shared: Arc<Shared>,
}

/// The calling thread's state: its page, the space it bound last, and its results that land at
/// the next enter.
struct ThreadPage {
    mapping: PageMapping,
    bound: u64,
    results: super::results::Pending,
    /// The call and the space of the system call exit whose argument copies page 1 holds; none
    /// once they were dropped or another exit came.
    copies: Option<(u64, u64)>,
    /// The FPU part of a signal frame left for the next enter of the space of this serial.
    fpu: Option<(agentrun_sentry_kernel::platform::FrameFpu, u64)>,
}

thread_local! {
    static PAGE: RefCell<Option<ThreadPage>> = const { RefCell::new(None) };
}

impl LinuxSpace {
    /// The copy of `addr` the last exit of this space made, of the kind asked.
    fn copied(&self, addr: u64, string: bool, want: usize) -> Option<Vec<u8>> {
        PAGE.with(|cell| {
            let slot = cell.borrow();
            let page = slot.as_ref()?;
            let (nr, serial) = page.copies?;
            if serial != self.first.serial {
                return None;
            }
            let (off, len) = super::copies::lookup(&page.mapping, nr, addr, string, want)?;
            super::copies::bytes(&page.mapping, off, len)
        })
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

    fn via(&self) -> Via<'_> {
        Via::Ioctl(self.fd())
    }

    /// Writes the calling thread's waiting results now, before another request: one load decides
    /// the common case of none. A failed write answers `EFAULT`.
    fn flush(&self) -> SysResult<()> {
        PAGE.with(|cell| {
            let mut slot = cell.borrow_mut();
            let Some(page) = slot.as_mut() else {
                return Ok(());
            };
            if page.results.count == 0 {
                return Ok(());
            }
            let mine = page.results.serial == self.first.serial;
            let waiting = super::results::waiting(&page.mapping, &page.results);
            super::results::clear(&page.mapping, &mut page.results);
            if !mine {
                return Ok(());
            }
            for (addr, bytes) in waiting? {
                device::write(self.via(), addr, &bytes).map_err(|_| Errno::EFAULT)?;
            }
            Ok(())
        })
    }
}

/// The word of `rax` in the register file.
const RAX_WORD: usize = 10;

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
        bound: 0,
        results: super::results::Pending::default(),
        copies: None,
        fpu: None,
    })
}

/// A thread whose tenant thread ended binds the spare space and records no bound space: the
/// spare holds no application memory.
pub fn release_thread(shared: &Shared) -> SysResult<()> {
    PAGE.with(|p| {
        if let Some(page) = p.borrow_mut().as_mut() {
            super::results::clear(&page.mapping, &mut page.results);
            super::answers::reset(&page.mapping);
            super::copies::drop_all(&page.mapping);
            page.copies = None;
            take_fpu_op(page);
            device::bind(shared.spare.as_fd())?;
            page.bound = shared.spare_serial;
        }
        Ok(())
    })
}

/// The calling thread's page goes with the thread: the registry forgets it first.
pub fn forget_thread(shared: &Shared) {
    let tid = super::sys::gettid();
    shared.pages.lock().retain(|&(t, _)| t != tid);
    PAGE.with(|p| drop(p.borrow_mut().take()));
}

/// Takes back the FPU part of a frame that no enter made: the page's operation becomes 0.
fn take_fpu_op(page: &mut ThreadPage) -> Option<agentrun_sentry_kernel::platform::FrameFpu> {
    let (op, _) = page.fpu.take()?;
    if let Some(w) = page.mapping.word32(offsets::FPU_OP) {
        w.store(0, Ordering::Relaxed);
    }
    Some(op)
}

fn store_regs(m: &PageMapping, regs: &Regs) -> SysResult<()> {
    for (i, w) in regs.words().iter().enumerate() {
        m.word64(offsets::REGS + 8 * i)
            .ok_or(Errno::EIO)?
            .store(*w, Ordering::Relaxed);
    }
    Ok(())
}

fn load_regs(m: &PageMapping) -> SysResult<Regs> {
    let mut w = [0u64; 20];
    for (i, slot) in w.iter_mut().enumerate() {
        *slot = m
            .word64(offsets::REGS + 8 * i)
            .ok_or(Errno::EIO)?
            .load(Ordering::Relaxed);
    }
    Ok(RegisterFile::from_words(w))
}

fn word32(m: &PageMapping, at: usize) -> SysResult<u32> {
    Ok(m.word32(at).ok_or(Errno::EIO)?.load(Ordering::Relaxed))
}

fn word64(m: &PageMapping, at: usize) -> SysResult<u64> {
    Ok(m.word64(at).ok_or(Errno::EIO)?.load(Ordering::Relaxed))
}

/// Whether an address is canonical in a 48-bit address space.
pub fn canonical(addr: u64) -> bool {
    let top = addr >> 47;
    top == 0 || top == 0x1_ffff
}

impl SpaceCore for LinuxSpace {
    fn enter(&self, regs: &mut Regs) -> SysResult<Exit> {
        PAGE.with(|cell| {
            let mut slot = cell.borrow_mut();
            if slot.is_none() {
                *slot = Some(attach(&self.shared)?);
            }
            let page = slot.as_mut().ok_or(Errno::EIO)?;
            if page.bound != self.first.serial {
                device::bind(self.fd())?;
                page.bound = self.first.serial;
            }
            if !canonical(regs.gsbase) {
                return Err(Errno::EINVAL);
            }
            // Results of another space never land here, nor its FPU part of a frame.
            if page.results.count > 0 && page.results.serial != self.first.serial {
                super::results::clear(&page.mapping, &mut page.results);
            }
            if page
                .fpu
                .is_some_and(|(_, serial)| serial != self.first.serial)
            {
                take_fpu_op(page);
            }
            store_regs(&page.mapping, regs)?;
            super::cpu::set_gs_base(regs.gsbase);
            page.copies = None;
            let mut answer = device::enter();
            // A result that could not land: the call answers `EFAULT`, once.
            if answer == Err(Errno::EFAULT) && page.results.count > 0 {
                super::results::clear(&page.mapping, &mut page.results);
                page.mapping
                    .word64(offsets::REGS + 8 * RAX_WORD)
                    .ok_or(Errno::EIO)?
                    .store((-(Errno::EFAULT.0 as i64)) as u64, Ordering::Relaxed);
                answer = device::enter();
            }
            page.results = super::results::Pending::default();
            // The switcher made the FPU part (or left it in the page and answered `ENTER_FPU`).
            page.fpu = None;
            let m = &page.mapping;
            match answer {
                Ok(0) => {}
                Ok(ENTER_FPU) => return Ok(Exit::FrameFailed),
                Ok(ENTER_CALL) => {
                    let state = m.word32(offsets::CALL_STATE).ok_or(Errno::EIO)?;
                    let was = state.swap(0, Ordering::Relaxed);
                    if was == CALL_NOT_RUN {
                        return Ok(Exit::CallNotRun);
                    }
                    let result = word64(m, offsets::CALL_RESULT)? as i64;
                    return Ok(if result >= 0 {
                        Exit::CallShort {
                            count: result as u64,
                        }
                    } else {
                        Exit::CallFailed {
                            errno: (-result) as i32,
                        }
                    });
                }
                Ok(_) => return Err(Errno::EIO),
                Err(e) => return Err(e),
            }
            let gs = super::cpu::gs_base();
            *regs = load_regs(m)?;
            regs.gsbase = gs;
            let reason = word32(m, offsets::EXIT_REASON)?;
            let code = word32(m, offsets::EXIT_CODE)?;
            match ExitReason::from_raw(reason) {
                Some(ExitReason::Syscall) => {
                    page.copies = Some((u64::from(code), self.first.serial));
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
                        addr: word64(m, offsets::EXIT_ADDR)?,
                        error: word64(m, offsets::EXIT_ERROR)?,
                    })
                }
                Some(ExitReason::Signal) => Ok(Exit::Signal),
                Some(ExitReason::Kick) => Ok(Exit::Kick),
                None => Err(Errno::EIO),
            }
        })
    }

    fn answers(&self, on: bool) -> bool {
        PAGE.with(|cell| {
            cell.borrow()
                .as_ref()
                .is_some_and(|page| super::answers::enable(&page.mapping, on))
        })
    }

    fn answered(&self) -> u64 {
        PAGE.with(|cell| {
            cell.borrow()
                .as_ref()
                .and_then(|page| page.mapping.word64(offsets::ANSWERED))
                .map_or(0, |w| w.load(Ordering::Relaxed))
        })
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
        PAGE.with(|cell| {
            cell.borrow()
                .as_ref()
                .is_some_and(|page| super::answers::publish(&page.mapping, nr, answer))
        })
    }

    fn arm_call(&self, nr: u32, args: [u64; 6], pass: u32, least: u64) -> bool {
        PAGE.with(|cell| {
            let slot = cell.borrow();
            let Some(page) = slot.as_ref() else {
                return false;
            };
            // No call joins results that wait for the same enter.
            if page.results.count > 0 {
                return false;
            }
            super::carried::arm(&page.mapping, nr, args, pass, least)
        })
    }

    fn call_done(&self) -> Option<SysResult<u64>> {
        PAGE.with(|cell| {
            let slot = cell.borrow();
            let page = slot.as_ref()?;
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
        })
    }

    fn cancel_call(&self) {
        PAGE.with(|cell| {
            if let Some(page) = cell.borrow().as_ref()
                && let Some(state) = page.mapping.word32(offsets::CALL_STATE)
            {
                state.store(0, Ordering::Relaxed);
            }
        });
    }

    fn defer_write(&self, addr: u64, bytes: &[u8]) -> bool {
        PAGE.with(|cell| {
            let mut slot = cell.borrow_mut();
            let Some(page) = slot.as_mut() else {
                return false;
            };
            super::results::defer(
                &page.mapping,
                &mut page.results,
                self.first.serial,
                addr,
                bytes,
            )
        })
    }

    fn flush_writes(&self) -> SysResult<()> {
        self.flush()
    }

    fn defer_fpu(&self, op: agentrun_sentry_kernel::platform::FrameFpu) -> bool {
        use agentrun_aspace_sys::page::{FPU_INIT, FPU_RESTORE, FPU_SAVE};
        use agentrun_sentry_kernel::platform::FrameFpu;
        PAGE.with(|cell| {
            let mut slot = cell.borrow_mut();
            let Some(page) = slot.as_mut() else {
                return false;
            };
            // One operation waits at most, and never beside an armed call.
            if page.fpu.is_some()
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
            page.fpu = Some((op, self.first.serial));
            true
        })
    }

    fn take_fpu(&self) -> Option<agentrun_sentry_kernel::platform::FrameFpu> {
        PAGE.with(|cell| {
            let mut slot = cell.borrow_mut();
            let page = slot.as_mut()?;
            take_fpu_op(page)
        })
    }

    fn drop_copied(&self) {
        PAGE.with(|cell| {
            if let Some(page) = cell.borrow_mut().as_mut() {
                page.copies = None;
                super::copies::drop_all(&page.mapping);
            }
        });
    }

    fn copied_bytes(&self, addr: u64, buf: &mut [u8]) -> bool {
        match self.copied(addr, false, buf.len()) {
            Some(b) if b.len() >= buf.len() => {
                buf.copy_from_slice(&b[..buf.len()]);
                true
            }
            _ => false,
        }
    }

    fn copied_string(&self, addr: u64, out: &mut Vec<u8>) -> bool {
        match self.copied(addr, true, 0) {
            Some(b) => {
                *out = b;
                true
            }
            None => false,
        }
    }

    fn kick(&self, tid: i32) -> SysResult<()> {
        device::kick(self.fd(), tid)
    }

    fn read(&self, addr: u64, buf: &mut [u8]) -> SysResult<()> {
        self.flush()?;
        device::read(self.via(), addr, buf)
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

impl SpaceFs for LinuxSpace {}

impl SpaceIo for LinuxSpace {
    fn io(&self, op: u32, fd: i32, ranges: &[(u64, u64)], offset: u64) -> SysResult<u64> {
        self.flush()?;
        let offset = i64::try_from(offset).map_err(|_| Errno::EINVAL)?;
        let list: Vec<Iovec> = ranges
            .iter()
            .map(|&(addr, length)| Iovec { addr, length })
            .collect();
        device::io_file(self.via(), op, fd, &list, offset)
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
        device::atomic(self.via(), addr, op)
    }
}

/// The raw number of a space's descriptor, for a test of the record.
pub fn raw_fd(space: &LinuxSpace) -> i32 {
    space.fd().as_raw_fd()
}
