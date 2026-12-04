//! The test host's part of the memory subsystem (and of the exec's reads of a program).
//!
//! - A **space** keeps the protection of each page it maps, so a test compares the record with
//!   what the "guest kernel" holds; each request is logged, and a test scripts the next answer
//!   of any request. `fork` and `handle` make new test spaces, found again with [`space`].
//! - The **host** serves programs a test scripts by path ([`Image`]); an unscripted path
//!   answers `ENOSYS`, as every unscripted part of the test host refuses. Its random bytes are a
//!   scripted seed (all zeros by default).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::{TestHost, TestSpace, locked};
use crate::exec::ExecFile;
use crate::mm::{HostMm, SpaceMap, SpaceMm};
use crate::platform::{Errno, Exit, HostCore, Space, SpaceCore, SysResult};

/// The first descriptor of a scripted program.
pub const FD_IMAGES: i32 = 3000;

/// A request of a test space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MmLog {
    Map(SpaceMap),
    Unmap(u64, u64),
    Protect(u64, u64, u32),
    Advise(u64, u64, i32),
    Remap(u64, u64, Option<u64>, u64),
    SetExe(i32),
    Fork,
    Handle,
}

/// The kinds of request a test scripts an answer for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MmOp {
    Map,
    Unmap,
    Protect,
    Advise,
    Remap,
    SetExe,
    Fork,
    Handle,
}

/// The memory subsystem's scripts of a space.
#[derive(Debug, Default)]
pub struct SpaceMmScript {
    /// Each mapped page's protection.
    pages: Mutex<BTreeMap<u64, u32>>,
    log: Mutex<Vec<MmLog>>,
    fails: Mutex<HashMap<MmOp, VecDeque<Errno>>>,
    vdso: AtomicU64,
    /// The executable the space holds.
    pub exe: AtomicI32,
    /// The exits a fork's or a handle's new space answers.
    fork_exits: Mutex<VecDeque<SysResult<Exit>>>,
    /// The resident pages the space's `STAT` answers.
    pub resident: AtomicU64,
}

/// A program a test serves by path.
#[derive(Clone, Debug, Default)]
pub struct Image {
    pub bytes: Arc<Vec<u8>>,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub noexec: bool,
    pub nosuid: bool,
    /// The open answers this error instead.
    pub error: Option<Errno>,
}

impl Image {
    /// An executable regular file of these bytes.
    pub fn of(bytes: Vec<u8>) -> Image {
        Image {
            bytes: Arc::new(bytes),
            mode: 0o100_755,
            ..Image::default()
        }
    }
}

/// The memory subsystem's scripts of the host.
#[derive(Debug, Default)]
pub struct MmScript {
    images: Mutex<HashMap<Vec<u8>, Image>>,
    open: Mutex<HashMap<i32, Image>>,
    next_fd: AtomicI32,
    seed: Mutex<Vec<u8>>,
    minsigstksz: AtomicU64,
    pub opened: Mutex<Vec<Vec<u8>>>,
    /// The programs opened below a directory: (directory, name, resolve flags).
    pub opened_at: Mutex<Vec<(i32, Vec<u8>, u64)>>,
    /// Programs open below a directory of the view, from the files subsystem's tree.
    by_view: std::sync::atomic::AtomicBool,
    pub synced: Mutex<Vec<i32>>,
    pub barriers: AtomicUsize,
    /// The descriptors the exec checked, and those it opened again.
    pub checked: Mutex<Vec<i32>>,
    pub reopened: Mutex<Vec<i32>>,
    /// The next re-open names another inode.
    pub reopen_other: std::sync::atomic::AtomicBool,
    /// The guest nice each sentry thread was given, by host thread ID.
    pub nice: Mutex<HashMap<i32, i32>>,
    /// The CPU mask each sentry thread was given, by host thread ID.
    pub affinity: Mutex<HashMap<i32, Vec<u8>>>,
    /// The flags of each `getrandom` the host made.
    pub random_flags: Mutex<Vec<u32>>,
    /// The guest yields.
    pub yields: AtomicUsize,
}

/// The CPUs of the test guest: four, so its mask is one word of which the low four bits count.
pub const TEST_CPUS: u8 = 0x0f;

static SPACES: Mutex<Vec<Arc<TestSpace>>> = Mutex::new(Vec::new());

/// The test space of `id` that a fork or a handle made, or that [`keep`] recorded.
pub fn space(id: usize) -> Option<Arc<TestSpace>> {
    locked(&SPACES).iter().find(|s| s.id() == id).cloned()
}

/// Records a space, so [`space`] finds it.
pub fn keep(s: &Arc<TestSpace>) {
    locked(&SPACES).push(Arc::clone(s));
}

impl TestHost {
    /// Serves `image` at `path`.
    pub fn add_image(&self, path: &[u8], image: Image) {
        locked(&self.mm.images).insert(path.to_vec(), image);
    }

    /// The random bytes the host answers, repeated.
    pub fn set_seed(&self, seed: &[u8]) {
        *locked(&self.mm.seed) = seed.to_vec();
    }

    /// The `AT_MINSIGSTKSZ` of the sentry's own vector.
    pub fn set_minsigstksz(&self, v: u64) {
        self.mm.minsigstksz.store(v, Ordering::SeqCst);
    }

    /// Programs open below a directory of the view, from the files subsystem's tree.
    pub fn exec_by_view(&self) {
        self.mm.by_view.store(true, Ordering::SeqCst);
    }

    /// The (directory, name, resolve flags) the exec opened below a directory.
    pub fn opened_at(&self) -> Vec<(i32, Vec<u8>, u64)> {
        locked(&self.mm.opened_at).clone()
    }

    /// The paths the exec opened.
    pub fn opened(&self) -> Vec<Vec<u8>> {
        locked(&self.mm.opened).clone()
    }
}

impl TestSpace {
    /// The next request of `op` answers `errno`.
    pub fn fail_next(&self, op: MmOp, errno: Errno) {
        locked(&self.mm.fails)
            .entry(op)
            .or_default()
            .push_back(errno);
    }

    /// The memory requests so far.
    pub fn mm_log(&self) -> Vec<MmLog> {
        locked(&self.mm.log).clone()
    }

    /// Each mapped page's protection.
    pub fn pages(&self) -> BTreeMap<u64, u32> {
        locked(&self.mm.pages).clone()
    }

    /// The next space a fork or a handle makes answers these exits.
    pub fn script_fork_exits(&self, exits: impl IntoIterator<Item = SysResult<Exit>>) {
        locked(&self.mm.fork_exits).extend(exits);
    }

    /// The resident pages the space's `STAT` answers.
    pub fn set_resident(&self, pages: u64) {
        self.mm.resident.store(pages, Ordering::SeqCst);
    }

    /// The space's vDSO text.
    pub fn set_vdso(&self, at: u64) {
        self.mm.vdso.store(at, Ordering::SeqCst);
    }

    fn request(&self, op: MmOp, entry: MmLog) -> SysResult<()> {
        locked(&self.mm.log).push(entry);
        match locked(&self.mm.fails)
            .get_mut(&op)
            .and_then(VecDeque::pop_front)
        {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    fn copy_of(&self) -> Arc<TestSpace> {
        let s = Arc::new(TestSpace::new());
        *locked(&s.memory) = locked(&self.memory).clone();
        *locked(&s.mm.pages) = locked(&self.mm.pages).clone();
        s.mm.vdso
            .store(self.mm.vdso.load(Ordering::SeqCst), Ordering::SeqCst);
        let exits = std::mem::take(&mut *locked(&self.mm.fork_exits));
        locked(&s.exits).extend(exits);
        keep(&s);
        s
    }
}

const PAGE: u64 = 4096;

impl SpaceMm for TestSpace {
    fn map(&self, req: &SpaceMap) -> SysResult<()> {
        self.request(MmOp::Map, MmLog::Map(*req))?;
        if !req.addr.is_multiple_of(PAGE) || req.len == 0 || !req.len.is_multiple_of(PAGE) {
            return Err(Errno::EINVAL);
        }
        let mut pages = locked(&self.mm.pages);
        let mut a = req.addr;
        while a < req.addr + req.len {
            pages.insert(a, req.prot);
            a += PAGE;
        }
        Ok(())
    }

    fn unmap(&self, addr: u64, len: u64) -> SysResult<()> {
        self.request(MmOp::Unmap, MmLog::Unmap(addr, len))?;
        let mut pages = locked(&self.mm.pages);
        let keys: Vec<u64> = pages.range(addr..addr + len).map(|(&k, _)| k).collect();
        for k in keys {
            pages.remove(&k);
        }
        Ok(())
    }

    fn protect(&self, addr: u64, len: u64, prot: u32) -> SysResult<()> {
        self.request(MmOp::Protect, MmLog::Protect(addr, len, prot))?;
        let mut pages = locked(&self.mm.pages);
        let mut a = addr;
        while a < addr + len {
            match pages.get_mut(&a) {
                Some(p) => *p = prot,
                None => return Err(Errno::ENOMEM),
            }
            a += PAGE;
        }
        Ok(())
    }

    fn advise(&self, addr: u64, len: u64, advice: i32) -> SysResult<()> {
        self.request(MmOp::Advise, MmLog::Advise(addr, len, advice))?;
        if !agentrun_aspace_sys::abi::MADVISE_ADVICE.contains(&advice) {
            return Err(Errno::EINVAL);
        }
        Ok(())
    }

    fn remap(&self, old: u64, old_len: u64, new_addr: Option<u64>, new_len: u64) -> SysResult<()> {
        self.request(MmOp::Remap, MmLog::Remap(old, old_len, new_addr, new_len))?;
        let mut pages = locked(&self.mm.pages);
        let prot = pages.get(&old).copied().unwrap_or(0);
        let keys: Vec<u64> = pages.range(old..old + old_len).map(|(&k, _)| k).collect();
        let to = new_addr.unwrap_or(old);
        for k in &keys {
            pages.remove(k);
        }
        let mut a = to;
        while a < to + new_len {
            pages.insert(a, prot);
            a += PAGE;
        }
        Ok(())
    }

    fn set_exe(&self, fd: i32) -> SysResult<()> {
        self.request(MmOp::SetExe, MmLog::SetExe(fd))?;
        self.mm.exe.store(fd, Ordering::SeqCst);
        Ok(())
    }

    fn fork(&self) -> SysResult<Arc<dyn Space>> {
        self.request(MmOp::Fork, MmLog::Fork)?;
        Ok(self.copy_of())
    }

    fn handle(&self) -> SysResult<Arc<dyn Space>> {
        self.request(MmOp::Handle, MmLog::Handle)?;
        // A handle names the same memory: the test space stands for the whole address space.
        let s = space(self.id());
        match s {
            Some(s) => Ok(s),
            None => Ok(self.copy_of()),
        }
    }

    fn vdso(&self) -> u64 {
        self.mm.vdso.load(Ordering::SeqCst)
    }
}

impl HostMm for TestHost {
    fn exec_random(&self, buf: &mut [u8]) -> SysResult<()> {
        let seed = locked(&self.mm.seed);
        for (i, b) in buf.iter_mut().enumerate() {
            *b = if seed.is_empty() {
                0
            } else {
                seed[i % seed.len()]
            };
        }
        Ok(())
    }

    fn exec_minsigstksz(&self) -> u64 {
        self.mm.minsigstksz.load(Ordering::SeqCst)
    }

    fn exec_open(&self, path: &[u8]) -> SysResult<ExecFile> {
        locked(&self.mm.opened).push(path.to_vec());
        let image = locked(&self.mm.images).get(path).cloned();
        let Some(image) = image else {
            return Err(Errno::ENOSYS);
        };
        if let Some(e) = image.error {
            return Err(e);
        }
        let fd = FD_IMAGES + self.mm.next_fd.fetch_add(1, Ordering::SeqCst);
        let file = ExecFile {
            fd,
            mode: image.mode,
            uid: image.uid,
            gid: image.gid,
            dev: 8,
            ino: u64::try_from(fd).unwrap_or(0),
            size: image.bytes.len() as u64,
            noexec: image.noexec,
            nosuid: image.nosuid,
            unreadable: false,
        };
        locked(&self.mm.open).insert(fd, image);
        Ok(file)
    }

    fn exec_opens_at(&self) -> bool {
        self.mm.by_view.load(Ordering::SeqCst)
    }

    /// The files subsystem's open of the name, read-only and non-blocking; a regular file's
    /// execute right checked in the worn identity; the bytes kept for the exec's reads.
    fn exec_open_at(&self, dir: i32, name: &[u8], resolve: u64) -> SysResult<ExecFile> {
        use crate::fs::HostFs;
        use crate::fs::types::{O_NONBLOCK, O_RDONLY, S_IFMT, S_IFREG};
        locked(&self.mm.opened_at).push((dir, name.to_vec(), resolve));
        let (fd, id) = self.open_at(dir, name, O_RDONLY | O_NONBLOCK, 0, resolve)?;
        let st = HostFs::fstat(self, fd)?;
        if st.mode & S_IFMT == S_IFREG {
            self.access_at(fd, b"", 1, 0)?;
        }
        let (bytes, noexec) = self.fs.content(fd).unwrap_or_default();
        let image = Image {
            bytes: Arc::new(bytes),
            mode: st.mode,
            uid: st.uid,
            gid: st.gid,
            noexec,
            nosuid: false,
            error: None,
        };
        let size = image.bytes.len() as u64;
        locked(&self.mm.open).insert(fd, image);
        Ok(ExecFile {
            fd,
            mode: st.mode,
            uid: st.uid,
            gid: st.gid,
            dev: id.dev,
            ino: id.ino,
            size,
            noexec,
            nosuid: false,
            unreadable: false,
        })
    }

    /// The files subsystem's descriptor: its attributes, a regular file's execute right and the
    /// read right in the worn identity; the bytes kept for the exec's reads when the descriptor
    /// reads.
    fn exec_check(&self, fd: i32) -> SysResult<ExecFile> {
        use crate::fs::HostFs;
        use crate::fs::types::{O_ACCMODE, O_PATH, O_WRONLY, S_IFMT, S_IFREG};
        locked(&self.mm.checked).push(fd);
        let st = HostFs::fstat(self, fd)?;
        if st.mode & S_IFMT == S_IFREG {
            self.access_at(fd, b"", 1, 0)?;
        }
        let unreadable = self.access_at(fd, b"", 4, 0).is_err();
        let (bytes, noexec) = self.fs.content(fd).unwrap_or_default();
        let size = bytes.len() as u64;
        let flags = self.fs.open_flags(fd).unwrap_or(O_PATH);
        if flags & O_PATH == 0 && flags & O_ACCMODE != O_WRONLY {
            let image = Image {
                bytes: Arc::new(bytes),
                mode: st.mode,
                uid: st.uid,
                gid: st.gid,
                ..Image::default()
            };
            locked(&self.mm.open).insert(fd, image);
        }
        Ok(ExecFile {
            fd,
            mode: st.mode,
            uid: st.uid,
            gid: st.gid,
            dev: st.dev,
            ino: st.ino,
            size,
            noexec,
            nosuid: false,
            unreadable,
        })
    }

    /// A read-only open of the object `fd` names, in the worn identity.
    fn exec_reopen(&self, fd: i32) -> SysResult<ExecFile> {
        use crate::fs::HostFs;
        locked(&self.mm.reopened).push(fd);
        let other = self.mm.reopen_other.swap(false, Ordering::SeqCst);
        let new = self.fs_reopen(fd, other)?;
        let st = HostFs::fstat(self, new)?;
        let (bytes, noexec) = self.fs.content(new).unwrap_or_default();
        let size = bytes.len() as u64;
        let image = Image {
            bytes: Arc::new(bytes),
            mode: st.mode,
            uid: st.uid,
            gid: st.gid,
            ..Image::default()
        };
        locked(&self.mm.open).insert(new, image);
        Ok(ExecFile {
            fd: new,
            mode: st.mode,
            uid: st.uid,
            gid: st.gid,
            dev: st.dev,
            ino: st.ino,
            size,
            noexec,
            nosuid: false,
            unreadable: false,
        })
    }

    fn exec_read(&self, fd: i32, offset: u64, buf: &mut [u8]) -> SysResult<usize> {
        let open = locked(&self.mm.open);
        let image = open.get(&fd).ok_or(Errno::EBADF)?;
        let bytes = &image.bytes;
        let Ok(off) = usize::try_from(offset) else {
            return Ok(0);
        };
        if off >= bytes.len() {
            return Ok(0);
        }
        let n = buf.len().min(bytes.len() - off);
        buf[..n].copy_from_slice(&bytes[off..off + n]);
        Ok(n)
    }

    fn sync_data(&self, fd: i32) -> SysResult<()> {
        locked(&self.mm.synced).push(fd);
        Ok(())
    }

    fn membarrier_global(&self) -> SysResult<()> {
        self.mm.barriers.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn sched_yield(&self) {
        self.mm.yields.fetch_add(1, Ordering::SeqCst);
        std::thread::yield_now();
    }

    fn set_nice(&self, tid: i32, nice: i32) -> SysResult<()> {
        let tid = if tid == 0 { self.gettid() } else { tid };
        locked(&self.mm.nice).insert(tid, nice);
        Ok(())
    }

    fn rr_interval(&self) -> SysResult<(i64, i64)> {
        Ok((0, 100_000_000))
    }

    fn cpu_mask_size(&self) -> usize {
        8
    }

    fn sched_getaffinity(&self, tid: i32, buf: &mut [u8]) -> SysResult<usize> {
        let mut mask = locked(&self.mm.affinity)
            .get(&tid)
            .cloned()
            .unwrap_or_else(|| vec![TEST_CPUS, 0, 0, 0, 0, 0, 0, 0]);
        mask.resize(8, 0);
        let n = buf.len().min(8);
        buf[..n].copy_from_slice(&mask[..n]);
        Ok(n)
    }

    fn sched_setaffinity(&self, tid: i32, mask: &[u8]) -> SysResult<()> {
        if mask.first().is_none_or(|b| b & TEST_CPUS == 0) {
            return Err(Errno::EINVAL);
        }
        locked(&self.mm.affinity).insert(tid, mask.to_vec());
        Ok(())
    }

    fn sysinfo(&self, out: &mut [u8; 112]) -> SysResult<()> {
        // Uptime 100 s, total RAM 1 GiB in units of 1 byte, the guest's own process count 7.
        out.fill(0);
        out[..8].copy_from_slice(&100u64.to_le_bytes());
        out[32..40].copy_from_slice(&(1u64 << 30).to_le_bytes());
        out[80..82].copy_from_slice(&7u16.to_le_bytes());
        out[104..108].copy_from_slice(&1u32.to_le_bytes());
        Ok(())
    }

    fn getrandom(&self, buf: &mut [u8], flags: u32) -> SysResult<usize> {
        locked(&self.mm.random_flags).push(flags);
        self.exec_random(buf).map(|()| buf.len())
    }
}

/// One program header of a built ELF file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seg {
    pub kind: u32,
    pub flags: u32,
    pub offset: u64,
    pub vaddr: u64,
    pub filesz: u64,
    pub memsz: u64,
    pub align: u64,
}

/// An x86_64 ELF file of `size` bytes: the header, the program headers at 64, and each payload
/// at its offset. The bytes past the headers are `0xcc` unless a payload names them.
pub fn elf_image(
    kind: u16,
    entry: u64,
    segs: &[Seg],
    size: usize,
    payloads: &[(u64, &[u8])],
) -> Vec<u8> {
    let mut b = vec![0xccu8; size.max(64 + 56 * segs.len())];
    b[..64].fill(0);
    b[..4].copy_from_slice(b"\x7fELF");
    b[4] = 2;
    b[5] = 1;
    b[6] = 1;
    b[16..18].copy_from_slice(&kind.to_le_bytes());
    b[18..20].copy_from_slice(&62u16.to_le_bytes());
    b[20..24].copy_from_slice(&1u32.to_le_bytes());
    b[24..32].copy_from_slice(&entry.to_le_bytes());
    b[32..40].copy_from_slice(&64u64.to_le_bytes());
    b[52..54].copy_from_slice(&64u16.to_le_bytes());
    b[54..56].copy_from_slice(&56u16.to_le_bytes());
    b[56..58].copy_from_slice(&(segs.len() as u16).to_le_bytes());
    for (i, s) in segs.iter().enumerate() {
        let o = 64 + 56 * i;
        let h = &mut b[o..o + 56];
        h.fill(0);
        h[0..4].copy_from_slice(&s.kind.to_le_bytes());
        h[4..8].copy_from_slice(&s.flags.to_le_bytes());
        h[8..16].copy_from_slice(&s.offset.to_le_bytes());
        h[16..24].copy_from_slice(&s.vaddr.to_le_bytes());
        h[24..32].copy_from_slice(&s.vaddr.to_le_bytes());
        h[32..40].copy_from_slice(&s.filesz.to_le_bytes());
        h[40..48].copy_from_slice(&s.memsz.to_le_bytes());
        h[48..56].copy_from_slice(&s.align.to_le_bytes());
    }
    for (at, bytes) in payloads {
        let at = *at as usize;
        b[at..at + bytes.len()].copy_from_slice(bytes);
    }
    b
}

/// A tiny static program: text at `0x40_0000` (its first page holds the headers), data at
/// `0x40_2100` with 0x100 file bytes and 0x2000 of memory; entry `0x40_0080`.
pub fn static_program() -> Vec<u8> {
    let segs = [
        Seg {
            kind: 1,
            flags: 5,
            offset: 0,
            vaddr: 0x40_0000,
            filesz: 0x1000,
            memsz: 0x1000,
            align: 0x1000,
        },
        Seg {
            kind: 1,
            flags: 6,
            offset: 0x1100,
            vaddr: 0x40_2100,
            filesz: 0x100,
            memsz: 0x2000,
            align: 0x1000,
        },
    ];
    elf_image(2, 0x40_0080, &segs, 0x1200, &[])
}
