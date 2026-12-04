//! System V shared memory: each segment a guest memfd, its attachments counted by mappings.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use super::ns::{
    EXEC, GetRules, IPC_INFO, IPC_RMID, IPC_SET, IPC_STAT, IpcNamespace, Obj, PERM_SIZE, Perm,
    READ, WRITE, get, put_i32, put_i64, put_u64,
};
use super::{namespace, now_secs, read_mem, reader_pid, write_mem};
use crate::context::ThreadContext;
use crate::mm::calls::{MemLimits, place_mapping};
use crate::mm::record::{USER_TOP, page_up};
use crate::mm::{Backing, MapFile, Mapping, SpaceMap};
use crate::platform::{Errno, HostFd, SysResult};

const PROT_READ: u32 = 1;
const PROT_WRITE: u32 = 2;
const PROT_EXEC: u32 = 4;
use crate::refusal::RefusalKind;
use crate::task::Credentials;
use crate::task::cred::CAP_IPC_LOCK;
use crate::task::rlimit::RLIMIT_MEMLOCK;

/// The smallest segment.
pub const SHMMIN: u64 = 1;
/// The largest segment, and the namespace's pages at most.
pub const SHMMAX: u64 = u64::MAX - (1 << 24);
pub const SHMALL: u64 = SHMMAX;
/// Segments of one namespace.
pub const SHMMNI: usize = 4096;
/// Attachments of one process, as `IPC_INFO` shows it.
pub const SHMSEG: u64 = 4096;
/// The attach alignment.
pub const SHMLBA: u64 = 4096;
const PAGE: u64 = 4096;

pub const SHM_HUGETLB: i32 = 0o4000;
pub const SHM_RDONLY: i32 = 0o10000;
pub const SHM_RND: i32 = 0o20000;
pub const SHM_REMAP: i32 = 0o40000;
pub const SHM_EXEC: i32 = 0o100000;

/// Mode marks: removed while attached, and locked.
pub const SHM_DEST: u16 = 0o1000;
pub const SHM_LOCKED: u16 = 0o2000;

pub const SHM_LOCK: i32 = 11;
pub const SHM_UNLOCK: i32 = 12;
pub const SHM_STAT: i32 = 13;
pub const SHM_INFO: i32 = 14;
pub const SHM_STAT_ANY: i32 = 15;

/// The size of the segment's record.
pub const DS_SIZE: usize = 112;
/// The size of `struct shminfo64`.
pub const IPC_INFO_SIZE: usize = 72;
/// The size of `struct shm_info`.
pub const SHM_INFO_SIZE: usize = 48;

/// A segment.
#[derive(Debug)]
pub struct Segment {
    size: u64,
    memfd: HostFd,
    atime: i64,
    dtime: i64,
    ctime: i64,
    cpid: i32,
    lpid: i32,
    /// The file records of the mappings that attach it: each mapping (a fork's and a split's
    /// too) holds one reference, so the count of references is the count of attachments.
    attaches: Vec<Weak<MapFile>>,
}

impl Segment {
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The attachments: the mappings that hold the segment's file records.
    pub fn attachments(&self) -> u64 {
        self.attaches.iter().map(|w| w.strong_count() as u64).sum()
    }

    pub fn memfd(&self) -> &HostFd {
        &self.memfd
    }

    fn pages(&self) -> u64 {
        self.size.div_ceil(PAGE)
    }
}

/// The memfd's name: `SYSV` and the key as 8 hexadecimal digits.
pub fn memfd_name(key: i32) -> Vec<u8> {
    format!("SYSV{:08x}", key as u32).into_bytes()
}

/// The mapping's name.
pub fn mapping_name(key: i32) -> Vec<u8> {
    format!("/SYSV{:08x} (deleted)", key as u32).into_bytes()
}

/// Removes the segments marked `SHM_DEST` whose last attachment went: the address map drops its
/// records with no hook of ours, so each call that looks at segments sweeps first.
fn sweep(ns: &IpcNamespace) {
    let mut reg = ns.shm.lock();
    let gone: Vec<Arc<Obj<Segment>>> = reg
        .all()
        .filter(|o| {
            let s = o.state.lock();
            s.perm.mode & SHM_DEST != 0 && s.inner.attachments() == 0
        })
        .cloned()
        .collect();
    for o in gone {
        let mut s = o.state.lock();
        s.removed = true;
        ns.shm_pages.fetch_sub(s.inner.pages(), Ordering::AcqRel);
        drop(s);
        reg.remove(&o);
    }
}

/// `shmget`.
pub fn shmget(ctx: &mut ThreadContext) -> SysResult<u64> {
    let key = ctx.arg_i32(0);
    let size = ctx.arg(1);
    let flags = ctx.arg_i32(2);
    let ns = namespace(ctx);
    sweep(&ns);
    let creds = ctx.thread.creds.get();
    let now = now_secs(ctx);
    let pid = ctx.process.id();
    let mut refused = None;
    let id = get(
        &ns.shm,
        &creds,
        GetRules {
            owner: &ns.owner(),
            key,
            flags,
            check: &|s: &Segment| {
                if s.size < size {
                    Err(Errno::EINVAL)
                } else {
                    Ok(())
                }
            },
        },
        |reg| {
            if !(SHMMIN..=SHMMAX).contains(&size) {
                return Err(Errno::EINVAL);
            }
            let pages = size.div_ceil(PAGE);
            ns.shm_pages
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |p| {
                    p.checked_add(pages).filter(|&t| t <= SHMALL)
                })
                .map_err(|_| Errno::ENOSPC)?;
            let give_back = |e: Errno| {
                ns.shm_pages.fetch_sub(pages, Ordering::AcqRel);
                e
            };
            if flags & SHM_HUGETLB != 0 {
                let errno = if creds.has(CAP_IPC_LOCK) || in_group_zero(&creds) {
                    Errno::ENOMEM
                } else {
                    Errno::EPERM
                };
                refused = Some(errno);
                return Err(give_back(errno));
            }
            let host = Arc::clone(ctx.host());
            let raw = host.ipc_memfd(&memfd_name(key), size).map_err(give_back)?;
            let memfd = HostFd::new(raw, host);
            let segment = Segment {
                size,
                memfd,
                atime: 0,
                dtime: 0,
                ctime: now,
                cpid: pid,
                lpid: 0,
                attaches: Vec::new(),
            };
            match reg.insert(Perm::new(key, flags, &creds), segment) {
                Ok(o) => Ok(o.id),
                Err(e) => Err(give_back(e)),
            }
        },
    );
    if let Some(errno) = refused {
        return Err(ctx.refuse(RefusalKind::HugeShm, errno));
    }
    Ok(id? as u64)
}

fn in_group_zero(creds: &Credentials) -> bool {
    creds.egid == 0 || creds.groups.binary_search(&0).is_ok()
}

/// What `shmat`'s checks answer: the address to map at (`None` lets the sentry pick), the
/// protection, whether it replaces, and the segment.
#[derive(Debug)]
pub struct ShmMap {
    pub addr: Option<u64>,
    pub len: u64,
    pub write: bool,
    pub exec: bool,
    pub remap: bool,
    pub name: Vec<u8>,
    pub id: i32,
    pub memfd: HostFd,
    seg: Arc<Obj<Segment>>,
}

/// `shmat`'s checks in order: a negative ID; an unaligned address without `SHM_RND`; `SHM_REMAP`
/// with an address of 0 or one that rounds to 0; the lookup; the access check; a removed
/// segment.
pub fn shmat_checks(ctx: &mut ThreadContext) -> SysResult<ShmMap> {
    let id = ctx.arg_i32(0);
    let mut addr = ctx.arg(1);
    let flags = ctx.arg_i32(2);
    if id < 0 {
        return Err(Errno::EINVAL);
    }
    let fixed = addr != 0;
    if addr != 0 {
        if addr & (SHMLBA - 1) != 0 {
            if flags & SHM_RND == 0 {
                return Err(Errno::EINVAL);
            }
            addr &= !(SHMLBA - 1);
            if addr == 0 && flags & SHM_REMAP != 0 {
                return Err(Errno::EINVAL);
            }
        }
    } else if flags & SHM_REMAP != 0 {
        return Err(Errno::EINVAL);
    }
    let write = flags & SHM_RDONLY == 0;
    let exec = flags & SHM_EXEC != 0;
    let mut want = READ;
    if write {
        want |= WRITE;
    }
    if exec {
        want |= EXEC;
    }
    let ns = namespace(ctx);
    sweep(&ns);
    let obj = ns.shm.lock().by_id(id)?;
    let creds = ctx.thread.creds.get();
    let s = obj.state.lock();
    if !s.perm.allows(&creds, &ns.owner(), want) {
        return Err(Errno::EACCES);
    }
    if s.removed {
        return Err(Errno::EIDRM);
    }
    let req = ShmMap {
        addr: fixed.then_some(addr),
        len: s.inner.size,
        write,
        exec,
        remap: flags & SHM_REMAP != 0,
        name: mapping_name(s.perm.key),
        id: obj.id,
        memfd: s.inner.memfd.clone(),
        seg: Arc::clone(&obj),
    };
    drop(s);
    Ok(req)
}

/// `shmat`: the checks, then a shared mapping of the segment's memfd, named
/// `/SYSV<key> (deleted)`. A given address stays a fixed request; one that meets a mapping
/// without `SHM_REMAP`, or an end that wraps, answers `EINVAL`; `RLIMIT_AS` applies.
pub fn shmat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let req = shmat_checks(ctx)?;
    let len = page_up(req.len).ok_or(Errno::ENOMEM)?;
    let limits = MemLimits::of(ctx);
    let map = ctx.process.mm.map.get();
    let mut m = map.lock();
    let (at, replaced) = match req.addr {
        Some(a) => {
            let end = a
                .checked_add(len)
                .filter(|&e| e <= USER_TOP)
                .ok_or(Errno::EINVAL)?;
            if !req.remap && m.any_overlap(a, end) {
                return Err(Errno::EINVAL);
            }
            (a, m.bytes_in(a, end))
        }
        None => (
            place_mapping(&m, 0, len, Some(0), false).ok_or(Errno::ENOMEM)?,
            0,
        ),
    };
    if limits.as_passes(&m, replaced, len) {
        return Err(Errno::ENOMEM);
    }
    let prot =
        PROT_READ | if req.write { PROT_WRITE } else { 0 } | if req.exec { PROT_EXEC } else { 0 };
    ctx.space.map(&SpaceMap {
        addr: at,
        len,
        offset: 0,
        prot,
        shared: true,
        noreserve: false,
        populate: false,
        fd: Some(req.memfd.raw()),
    })?;
    m.cut(at, at + len);
    let file = Arc::new(MapFile {
        fd: req.memfd.clone(),
        path: Arc::from(req.name.as_slice()),
        dev: 0,
        ino: 0,
        sysv: Some(req.id),
    });
    m.insert(Mapping {
        shared: true,
        backing: Backing::File(Arc::clone(&file)),
        may_write: req.write,
        ..Mapping::anon(at, at + len, prot)
    });
    drop(m);
    let now = now_secs(ctx);
    let mut s = req.seg.state.lock();
    s.inner.attaches.retain(|w| w.strong_count() > 0);
    s.inner.attaches.push(Arc::downgrade(&file));
    s.inner.atime = now;
    s.inner.lpid = ctx.process.id();
    Ok(at)
}

/// `shmdt`: an unaligned address `EINVAL`; the first mapping of a segment whose distance from the
/// address equals its offset, none `EINVAL`; it unmaps that mapping and every later part of the
/// same segment within the segment's size.
pub fn shmdt(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    if addr & (SHMLBA - 1) != 0 {
        return Err(Errno::EINVAL);
    }
    let ns = namespace(ctx);
    let map = ctx.process.mm.map.get();
    let mut m = map.lock();
    let first = m.iter().find_map(|r| match &r.backing {
        Backing::File(f) if f.sysv.is_some() && r.start >= addr && r.start - addr == r.offset => {
            Some(Arc::clone(f))
        }
        _ => None,
    });
    let file = first.ok_or(Errno::EINVAL)?;
    let id = file.sysv.unwrap_or(-1);
    let seg = ns.shm.lock().by_id(id).ok();
    let size = seg.as_ref().map_or(0, |o| o.state.lock().inner.size).max(1);
    let end = page_up(size).map_or(USER_TOP, |l| addr.saturating_add(l).min(USER_TOP));
    let parts: Vec<(u64, u64)> = m
        .overlapping(addr, end)
        .filter(|r| matches!(&r.backing, Backing::File(f) if Arc::ptr_eq(f, &file)))
        .map(|r| (r.start, r.end.min(end)))
        .collect();
    for (start, stop) in parts {
        ctx.space.unmap(start, stop - start)?;
        m.cut(start, stop);
    }
    drop(m);
    drop(file);
    if let Some(o) = seg {
        let now = now_secs(ctx);
        let mut s = o.state.lock();
        s.inner.dtime = now;
        s.inner.lpid = ctx.process.id();
    }
    sweep(&ns);
    Ok(0)
}

/// `shmctl`.
pub fn shmctl(ctx: &mut ThreadContext) -> SysResult<u64> {
    let id = ctx.arg_i32(0);
    let cmd = ctx.arg_i32(1);
    let buf = ctx.arg(2);
    if id < 0 || cmd < 0 {
        return Err(Errno::EINVAL);
    }
    let ns = namespace(ctx);
    sweep(&ns);
    let creds = ctx.thread.creds.get();
    match cmd {
        IPC_INFO => {
            let max = ns.shm.lock().max_index();
            let mut info = [0u8; IPC_INFO_SIZE];
            put_u64(&mut info, 0, SHMMAX);
            put_u64(&mut info, 8, SHMMIN);
            put_u64(&mut info, 16, SHMMNI as u64);
            put_u64(&mut info, 24, SHMSEG);
            put_u64(&mut info, 32, SHMALL);
            write_mem(ctx, buf, &info)?;
            Ok(max as u64)
        }
        SHM_INFO => {
            let (max, in_use) = {
                let reg = ns.shm.lock();
                (reg.max_index(), reg.in_use())
            };
            let pages = ns.shm_pages.load(Ordering::Acquire);
            let mut info = [0u8; SHM_INFO_SIZE];
            put_i32(&mut info, 0, in_use as i32);
            put_u64(&mut info, 8, pages);
            put_u64(&mut info, 16, pages);
            write_mem(ctx, buf, &info)?;
            Ok(max as u64)
        }
        IPC_STAT | SHM_STAT | SHM_STAT_ANY => {
            let obj = if cmd == IPC_STAT {
                ns.shm.lock().by_id(id)?
            } else {
                ns.shm.lock().by_index(id)?
            };
            let record = {
                let s = obj.state.lock();
                if cmd != SHM_STAT_ANY && !s.perm.allows(&creds, &ns.owner(), READ) {
                    return Err(Errno::EACCES);
                }
                let seg = &s.inner;
                let mut out = [0u8; DS_SIZE];
                s.perm
                    .encode(&mut out[..PERM_SIZE], &ctx.thread.creds.get().userns);
                put_u64(&mut out, 48, seg.size);
                put_i64(&mut out, 56, seg.atime);
                put_i64(&mut out, 64, seg.dtime);
                put_i64(&mut out, 72, seg.ctime);
                put_i32(&mut out, 80, reader_pid(ctx, seg.cpid));
                put_i32(&mut out, 84, reader_pid(ctx, seg.lpid));
                put_u64(&mut out, 88, seg.attachments());
                out
            };
            write_mem(ctx, buf, &record)?;
            Ok(if cmd == IPC_STAT { 0 } else { obj.id as u64 })
        }
        IPC_SET => {
            let record = read_mem(ctx, buf, DS_SIZE)?;
            let obj = ns.shm.lock().by_id(id)?;
            let mut s = obj.state.lock();
            if !s.perm.may_change(&creds, &ns.owner()) {
                return Err(Errno::EPERM);
            }
            s.perm.set_from(&record, &creds.userns)?;
            s.inner.ctime = now_secs(ctx);
            Ok(0)
        }
        IPC_RMID => {
            let obj = ns.shm.lock().by_id(id)?;
            let mut reg = ns.shm.lock();
            let mut s = obj.state.lock();
            if !s.perm.may_change(&creds, &ns.owner()) {
                return Err(Errno::EPERM);
            }
            if s.inner.attachments() == 0 {
                s.removed = true;
                ns.shm_pages.fetch_sub(s.inner.pages(), Ordering::AcqRel);
                drop(s);
                reg.remove(&obj);
            } else {
                s.perm.mode |= SHM_DEST;
                s.perm.key = super::ns::IPC_PRIVATE;
                drop(s);
                reg.forget_key(&obj);
            }
            Ok(0)
        }
        SHM_LOCK | SHM_UNLOCK => {
            let memlock = ctx.process.state.lock().rlimits.get(RLIMIT_MEMLOCK).soft;
            let obj = ns.shm.lock().by_id(id)?;
            let mut s = obj.state.lock();
            if !creds.has(CAP_IPC_LOCK) {
                if creds.euid != s.perm.uid && creds.euid != s.perm.cuid {
                    return Err(Errno::EPERM);
                }
                if cmd == SHM_LOCK && memlock == 0 {
                    return Err(Errno::EPERM);
                }
            }
            if cmd == SHM_LOCK {
                s.perm.mode |= SHM_LOCKED;
            } else {
                s.perm.mode &= !SHM_LOCKED;
            }
            Ok(0)
        }
        _ => Err(Errno::EINVAL),
    }
}

#[cfg(test)]
#[path = "shm.test.rs"]
mod tests;
