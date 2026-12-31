//! The test host's part of the I/O subsystem: a guest kernel in memory of the real objects the
//! I/O calls make (pipes, regular files and memfds, eventfds, epolls, inotify instances), shared by
//! the host's calls and the spaces' `IO` requests.
//!
//! The objects live in one registry of the test binary, under numbers from 1,000,000 that no other
//! descriptor of the test host takes, so parallel tests never share an object. The core's test host
//! asks [`readiness`] for a number it does not know, and tells [`closed`] each close.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use super::{TestHost, TestSpace};
use crate::context::ThreadContext;
use crate::fs::FileKind;
use crate::io::{HostIo, SpaceIo};
use crate::platform::{
    Errno, HostCore, POLLERR, POLLHUP, POLLIN, POLLOUT, PollEntry, SpaceCore, SysResult,
};
use agentrun_aspace_sys::abi::{IO_PREAD, IO_PWRITE, IO_READ, IO_WRITE};

/// The capacity of a test pipe.
pub const PIPE_CAPACITY: usize = 65_536;
/// `PIPE_BUF`.
pub const PIPE_BUF: usize = 4096;
/// The first number of the registry.
pub const FIRST_OBJECT: i32 = 1_000_000;

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A pipe's buffer.
#[derive(Debug, Default)]
pub struct Pipe {
    pub data: VecDeque<u8>,
    /// Packet mode: the length of each write, in order.
    pub packets: Option<VecDeque<usize>>,
    pub readers: usize,
    pub writers: usize,
    /// Counts each change that wakes a reader (data in, a writer's end), for edge-triggered
    /// interests.
    pub generation: u64,
    /// Counts each change that wakes a writer (data out, a reader's end).
    pub drained: u64,
}

impl Pipe {
    fn room(&self) -> usize {
        PIPE_CAPACITY - self.data.len()
    }
}

/// A regular file's or a memfd's bytes.
#[derive(Debug, Default)]
pub struct Bytes {
    pub data: Vec<u8>,
    pub generation: u64,
}

/// One open description of a regular file: the bytes and its own position.
#[derive(Debug)]
pub struct FileDesc {
    pub bytes: Arc<Mutex<Bytes>>,
    pub pos: Mutex<u64>,
    pub append: bool,
}

/// An eventfd's count.
#[derive(Debug, Default)]
pub struct Counter {
    pub count: u64,
    pub semaphore: bool,
    pub generation: u64,
}

/// One interest of a test epoll.
#[derive(Clone, Copy, Debug)]
struct Interest {
    events: u32,
    data: u64,
    /// The generation and readiness last reported, for an edge-triggered interest.
    reported: Option<((u64, u64), i16)>,
    /// A one-shot interest that fired.
    disabled: bool,
}

/// A test epoll: its interests by number.
#[derive(Debug, Default)]
pub struct Epoll {
    interests: BTreeMap<i32, Interest>,
}

/// An inotify instance's queue and watches.
#[derive(Debug, Default)]
pub struct Inotify {
    pub events: VecDeque<Vec<u8>>,
    pub watches: BTreeMap<i32, (i32, u32)>,
    pub next_wd: i32,
}

/// A number of the registry: the object it names.
#[derive(Clone, Debug)]
pub enum Object {
    PipeRead(Arc<Mutex<Pipe>>),
    PipeWrite(Arc<Mutex<Pipe>>),
    File(Arc<FileDesc>),
    Counter(Arc<Mutex<Counter>>),
    Epoll(Arc<Mutex<Epoll>>),
    Inotify(Arc<Mutex<Inotify>>),
}

/// The I/O subsystem's scripts: its objects live in the registry.
#[derive(Debug, Default)]
pub struct IoScript {
    /// The mirrors made, opened and removed, by path.
    pub mirrors: Mutex<Vec<MirrorLog>>,
    /// The guest has no cgroup2: a read of its cgroup tree answers `ENOENT`.
    pub no_cgroup: AtomicBool,
    /// The status flags each number's description keeps, as `F_SETFL` or
    /// [`IoScript::set_real_status`] set them: kept by the host, since the numbers of its pipes
    /// and sockets repeat in other tests' hosts.
    status: Mutex<HashMap<i32, u32>>,
    /// The record locks a process outside the sentry holds, by number, as
    /// [`IoScript::hold_outside`] planted them.
    outside: Mutex<HashMap<i32, Vec<OutsideLock>>>,
    /// Every record lock the sentry asked of the guest, in order.
    asked_locks: Mutex<Vec<AskedLock>>,
    /// The guest's filesystem holds no record lock: every one answers `ENOLCK`.
    pub no_record_locks: AtomicBool,
}

impl IoScript {
    /// Plants a record lock of a process outside the sentry on the bytes `[start, end]` of the
    /// description that number `fd` names.
    pub fn hold_outside(&self, fd: i32, write: bool, start: u64, end: u64) {
        locked(&self.outside)
            .entry(fd)
            .or_default()
            .push((write, start, end));
    }

    /// Frees every record lock a process outside the sentry held on number `fd`.
    pub fn drop_outside(&self, fd: i32) {
        locked(&self.outside).remove(&fd);
    }

    /// The record locks the sentry asked of the guest, in order, refused ones included.
    pub fn asked_locks(&self) -> Vec<AskedLock> {
        locked(&self.asked_locks).clone()
    }

    /// The first lock outside the sentry over `[start, end]` of `fd` that a lock of `write`
    /// conflicts with.
    fn outside_lock(&self, fd: i32, write: bool, start: u64, end: u64) -> Option<OutsideLock> {
        locked(&self.outside)
            .get(&fd)?
            .iter()
            .find(|(w, s, e)| *s <= end && start <= *e && (*w || write))
            .copied()
    }

    /// The status flags of number `fd`'s description, as the guest keeps them.
    pub fn real_status(&self, fd: i32) -> u32 {
        locked(&self.status).get(&fd).copied().unwrap_or(0)
    }

    /// Sets the status flags of number `fd`'s description, as a process outside the sentry that
    /// shares it would.
    pub fn set_real_status(&self, fd: i32, flags: u32) {
        locked(&self.status).insert(fd, flags);
    }
}

/// A record lock a process outside the sentry holds: its type, its first and its last byte.
pub type OutsideLock = (bool, u64, u64);
/// A record lock the sentry asked of the guest: the number, the type (`None` frees) and the
/// first and last byte.
pub type AskedLock = (i32, Option<bool>, u64, u64);

/// What a test host did with a mirror.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MirrorLog {
    Made(Vec<u8>, Option<Vec<Vec<u8>>>),
    Opened(Vec<u8>, u32),
    Removed(Vec<u8>),
}

static NEXT: AtomicI32 = AtomicI32::new(FIRST_OBJECT);
static OBJECTS: LazyLock<Mutex<HashMap<i32, Object>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static RANDOM: AtomicU64 = AtomicU64::new(0x9e37_79b9_7f4a_7c15);
/// The attribute flags and `fsxattr` of each descriptor the file requests named.
type Attrs = HashMap<i32, (u32, [u8; 28])>;
static ATTRS: LazyLock<Mutex<Attrs>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn add(object: Object) -> i32 {
    let fd = NEXT.fetch_add(1, Ordering::SeqCst);
    locked(&OBJECTS).insert(fd, object);
    fd
}

/// The object at a registry number.
pub fn object(fd: i32) -> Option<Object> {
    locked(&OBJECTS).get(&fd).cloned()
}

/// Makes a regular file of `bytes` in the registry and answers its number.
pub fn regular_file(bytes: &[u8]) -> i32 {
    let bytes = Arc::new(Mutex::new(Bytes {
        data: bytes.to_vec(),
        generation: 0,
    }));
    add(Object::File(Arc::new(FileDesc {
        bytes,
        pos: Mutex::new(0),
        append: false,
    })))
}

/// A second open of the registry file `raw`: a new number on the same bytes, as a second
/// `open` of one file gives; `None` where `raw` is no file.
pub fn file_again(raw: i32) -> Option<i32> {
    let Some(Object::File(f)) = object(raw) else {
        return None;
    };
    Some(add(Object::File(Arc::new(FileDesc {
        bytes: Arc::clone(&f.bytes),
        pos: Mutex::new(0),
        append: false,
    }))))
}

/// The bytes of a registry file.
pub fn file_bytes(fd: i32) -> Vec<u8> {
    match object(fd) {
        Some(Object::File(f)) => locked(&f.bytes).data.clone(),
        _ => panic!("registry number {fd} is no file"),
    }
}

/// The bytes a registry pipe holds.
pub fn pipe_bytes(fd: i32) -> Vec<u8> {
    match object(fd) {
        Some(Object::PipeRead(p) | Object::PipeWrite(p)) => {
            locked(&p).data.iter().copied().collect()
        }
        _ => panic!("registry number {fd} is no pipe"),
    }
}

/// Queues an inotify event of `wd` with `mask` and no name.
pub fn inotify_event(ifd: i32, wd: i32, mask: u32) {
    if let Some(Object::Inotify(i)) = object(ifd) {
        let mut e = Vec::with_capacity(16);
        e.extend_from_slice(&wd.to_ne_bytes());
        e.extend_from_slice(&mask.to_ne_bytes());
        e.extend_from_slice(&0u32.to_ne_bytes());
        e.extend_from_slice(&0u32.to_ne_bytes());
        locked(&i).events.push_back(e);
    }
}

/// The core's test host tells each close.
pub(super) fn closed(fd: i32) {
    let Some(object) = locked(&OBJECTS).remove(&fd) else {
        return;
    };
    match object {
        Object::PipeRead(p) => {
            let mut p = locked(&p);
            p.readers -= 1;
            p.drained += 1;
        }
        Object::PipeWrite(p) => {
            let mut p = locked(&p);
            p.writers -= 1;
            p.generation += 1;
        }
        _ => {}
    }
}

/// The poll events of a registry number, for the core's test host; `None` for a number the
/// registry does not hold.
pub(super) fn readiness(fd: i32) -> Option<i16> {
    let object = object(fd)?;
    Some(ready_of(&object).0)
}

/// The interests of an `epoll` of the registry; none for any other number.
pub(super) fn interests_of(epfd: i32) -> Option<Vec<i32>> {
    match object(epfd)? {
        Object::Epoll(e) => Some(locked(&e).interests.keys().copied().collect()),
        _ => None,
    }
}

/// Whether an `epoll` has something to tell of a number that is no object of the registry:
/// `ready` is what the number shows and `changes` counts its changes.
pub(super) fn tells(epfd: i32, fd: i32, ready: i16, changes: u64) -> bool {
    let Some(Object::Epoll(e)) = object(epfd) else {
        return false;
    };
    let e = locked(&e);
    let Some(i) = e.interests.get(&fd) else {
        return false;
    };
    let ready = ready & (i.events as i16 | POLLERR | POLLHUP);
    let side = |events: i16| {
        if i.events & events as u32 != 0 {
            changes
        } else {
            0
        }
    };
    let told =
        i.events & (1 << 31) != 0 && i.reported == Some(((side(POLLIN), side(POLLOUT)), ready));
    ready != 0 && !i.disabled && !told
}

/// The events ready on an object and its generations: of input, of output.
fn ready_of(obj: &Object) -> (i16, (u64, u64)) {
    match obj {
        Object::PipeRead(p) => {
            let p = locked(p);
            let mut r = 0;
            if !p.data.is_empty() {
                r |= POLLIN;
            }
            if p.writers == 0 {
                r |= POLLHUP;
            }
            (r, (p.generation, p.drained))
        }
        Object::PipeWrite(p) => {
            let p = locked(p);
            let mut r = 0;
            if p.readers == 0 {
                r |= POLLERR;
            } else if p.room() >= PIPE_BUF {
                r |= POLLOUT;
            }
            (r, (p.generation, p.drained))
        }
        Object::File(f) => {
            let g = locked(&f.bytes).generation;
            (POLLIN | POLLOUT, (g, g))
        }
        Object::Counter(c) => {
            let c = locked(c);
            let mut r = POLLOUT;
            if c.count > 0 {
                r |= POLLIN;
            }
            (r, (c.generation, c.generation))
        }
        Object::Epoll(e) => {
            let interests: Vec<(i32, Interest)> =
                locked(e).interests.iter().map(|(k, v)| (*k, *v)).collect();
            let ready = interests.iter().any(|(fd, i)| {
                !i.disabled
                    && object(*fd).is_some_and(|o| ready_of(&o).0 & (i.events as i16 | 0x18) != 0)
            });
            (if ready { POLLIN } else { 0 }, (0, 0))
        }
        Object::Inotify(i) => {
            let i = locked(i);
            let n = i.events.len() as u64;
            (if n == 0 { 0 } else { POLLIN }, (n, 0))
        }
    }
}

fn pipe_read(p: &Mutex<Pipe>, buf: &mut [u8]) -> SysResult<usize> {
    let mut p = locked(p);
    if buf.is_empty() {
        return Ok(0);
    }
    if p.data.is_empty() {
        return if p.writers == 0 {
            Ok(0)
        } else {
            Err(Errno::EAGAIN)
        };
    }
    let mut n = buf.len().min(p.data.len());
    if let Some(packets) = p.packets.as_mut() {
        let first = packets.pop_front().unwrap_or(0);
        n = buf.len().min(first);
        // The rest of a packet a short buffer did not take is lost, as the kernel drops it.
        for (i, b) in p.data.drain(..first).enumerate() {
            if i < n {
                buf[i] = b;
            }
        }
    } else {
        for (i, b) in p.data.drain(..n).enumerate() {
            buf[i] = b;
        }
    }
    p.drained += 1;
    Ok(n)
}

fn pipe_write(p: &Mutex<Pipe>, buf: &[u8]) -> SysResult<usize> {
    let mut p = locked(p);
    if buf.is_empty() {
        return Ok(0);
    }
    if p.readers == 0 {
        return Err(Errno::EPIPE);
    }
    let room = p.room();
    let n = if buf.len() <= PIPE_BUF {
        if room < buf.len() {
            return Err(Errno::EAGAIN);
        }
        buf.len()
    } else {
        if room == 0 {
            return Err(Errno::EAGAIN);
        }
        buf.len().min(room)
    };
    p.data.extend(&buf[..n]);
    if let Some(packets) = p.packets.as_mut() {
        packets.push_back(n);
    }
    p.generation += 1;
    Ok(n)
}

fn file_read(f: &FileDesc, buf: &mut [u8], offset: Option<u64>) -> SysResult<usize> {
    let b = locked(&f.bytes);
    let mut pos = locked(&f.pos);
    let at = offset.unwrap_or(*pos) as usize;
    let n = b.data.len().saturating_sub(at).min(buf.len());
    buf[..n].copy_from_slice(&b.data[at..at + n]);
    if offset.is_none() {
        *pos += n as u64;
    }
    Ok(n)
}

fn file_write(f: &FileDesc, buf: &[u8], offset: Option<u64>) -> SysResult<usize> {
    let mut b = locked(&f.bytes);
    let mut pos = locked(&f.pos);
    let at = if f.append {
        b.data.len()
    } else {
        offset.unwrap_or(*pos) as usize
    };
    if b.data.len() < at + buf.len() {
        b.data.resize(at + buf.len(), 0);
    }
    b.data[at..at + buf.len()].copy_from_slice(buf);
    if offset.is_none() || f.append {
        *pos = (at + buf.len()) as u64;
    }
    b.generation += 1;
    Ok(buf.len())
}

fn counter_read(c: &Mutex<Counter>, buf: &mut [u8]) -> SysResult<usize> {
    if buf.len() < 8 {
        return Err(Errno::EINVAL);
    }
    let mut c = locked(c);
    if c.count == 0 {
        return Err(Errno::EAGAIN);
    }
    let v = if c.semaphore { 1 } else { c.count };
    c.count -= v;
    c.generation += 1;
    buf[..8].copy_from_slice(&v.to_ne_bytes());
    Ok(8)
}

fn counter_write(c: &Mutex<Counter>, buf: &[u8]) -> SysResult<usize> {
    let v = buf
        .first_chunk::<8>()
        .map(|b| u64::from_ne_bytes(*b))
        .ok_or(Errno::EINVAL)?;
    if v == u64::MAX {
        return Err(Errno::EINVAL);
    }
    let mut c = locked(c);
    if u64::MAX - 1 - c.count < v {
        return Err(Errno::EAGAIN);
    }
    c.count += v;
    c.generation += 1;
    Ok(8)
}

fn object_read(object: &Object, buf: &mut [u8], offset: Option<u64>) -> SysResult<usize> {
    match object {
        Object::PipeRead(p) => pipe_read(p, buf),
        Object::File(f) => file_read(f, buf, offset),
        Object::Counter(c) => counter_read(c, buf),
        Object::Inotify(i) => {
            let mut i = locked(i);
            let Some(first) = i.events.front() else {
                return Err(Errno::EAGAIN);
            };
            if buf.len() < first.len() {
                return Err(Errno::EINVAL);
            }
            let mut n = 0;
            while let Some(e) = i.events.front() {
                if n + e.len() > buf.len() {
                    break;
                }
                buf[n..n + e.len()].copy_from_slice(e);
                n += e.len();
                i.events.pop_front();
            }
            Ok(n)
        }
        Object::PipeWrite(_) | Object::Epoll(_) => Err(Errno::EBADF),
    }
}

fn object_write(object: &Object, buf: &[u8], offset: Option<u64>) -> SysResult<usize> {
    match object {
        Object::PipeWrite(p) => pipe_write(p, buf),
        Object::File(f) => file_write(f, buf, offset),
        Object::Counter(c) => counter_write(c, buf),
        Object::Inotify(_) | Object::PipeRead(_) | Object::Epoll(_) => Err(Errno::EBADF),
    }
}

impl HostIo for TestHost {
    fn io_pipe(&self, packet: bool) -> SysResult<(i32, i32)> {
        let p = Arc::new(Mutex::new(Pipe {
            packets: packet.then(VecDeque::new),
            readers: 1,
            writers: 1,
            ..Pipe::default()
        }));
        Ok((
            add(Object::PipeRead(Arc::clone(&p))),
            add(Object::PipeWrite(p)),
        ))
    }

    fn io_eventfd(&self, initial: u32, semaphore: bool) -> SysResult<i32> {
        Ok(add(Object::Counter(Arc::new(Mutex::new(Counter {
            count: u64::from(initial),
            semaphore,
            generation: 0,
        })))))
    }

    fn io_memfd(&self, _name: &[u8], _sealing: bool) -> SysResult<i32> {
        Ok(regular_file(&[]))
    }

    fn io_read(&self, fd: i32, buf: &mut [u8], offset: Option<u64>) -> SysResult<usize> {
        match object(fd) {
            Some(o) => object_read(&o, buf, offset),
            None => HostCore::read(self, fd, buf),
        }
    }

    fn io_write(&self, fd: i32, buf: &[u8], offset: Option<u64>) -> SysResult<usize> {
        match object(fd) {
            Some(o) => object_write(&o, buf, offset),
            None => HostCore::write(self, fd, buf),
        }
    }

    fn io_lseek(&self, fd: i32, offset: i64, whence: u32) -> SysResult<u64> {
        match object(fd) {
            Some(Object::File(f)) => {
                let size = locked(&f.bytes).data.len() as i64;
                let mut pos = locked(&f.pos);
                let base = match whence {
                    0 => 0,
                    1 => *pos as i64,
                    2 => size,
                    _ => return Err(Errno::EINVAL),
                };
                let new = base.checked_add(offset).ok_or(Errno::EOVERFLOW)?;
                if new < 0 {
                    return Err(Errno::EINVAL);
                }
                *pos = new as u64;
                Ok(new as u64)
            }
            Some(Object::PipeRead(_) | Object::PipeWrite(_)) => Err(Errno::ESPIPE),
            Some(_) => Ok(0),
            None => Err(Errno::EBADF),
        }
    }

    fn io_size(&self, fd: i32) -> SysResult<u64> {
        match object(fd) {
            Some(Object::File(f)) => Ok(locked(&f.bytes).data.len() as u64),
            Some(_) => Ok(0),
            None => Err(Errno::EBADF),
        }
    }

    fn io_fionread(&self, fd: i32) -> SysResult<i32> {
        match object(fd) {
            Some(Object::PipeRead(p) | Object::PipeWrite(p)) => Ok(locked(&p).data.len() as i32),
            Some(Object::File(f)) => {
                let len = locked(&f.bytes).data.len() as u64;
                Ok(len.saturating_sub(*locked(&f.pos)) as i32)
            }
            Some(_) => Err(Errno::ENOTTY),
            None => self.waiting_bytes(fd).map(|n| n as i32).ok_or(Errno::EBADF),
        }
    }

    fn io_dup(&self, fd: i32) -> SysResult<i32> {
        let o = object(fd).ok_or(Errno::EBADF)?;
        match &o {
            Object::PipeRead(p) => locked(p).readers += 1,
            Object::PipeWrite(p) => locked(p).writers += 1,
            _ => {}
        }
        Ok(add(o))
    }

    fn io_fsync(&self, fd: i32, _data_only: bool) -> SysResult<()> {
        object(fd).map(|_| ()).ok_or(Errno::EBADF)
    }

    fn epoll_create(&self) -> SysResult<i32> {
        Ok(add(Object::Epoll(Arc::new(Mutex::new(Epoll::default())))))
    }

    fn epoll_ctl(&self, epfd: i32, op: u32, fd: i32, events: u32, data: u64) -> SysResult<()> {
        let Some(Object::Epoll(e)) = object(epfd) else {
            return Err(Errno::EINVAL);
        };
        let mut e = locked(&e);
        match op {
            1 => {
                if e.interests.contains_key(&fd) {
                    return Err(Errno::EEXIST);
                }
                e.interests.insert(
                    fd,
                    Interest {
                        events,
                        data,
                        reported: None,
                        disabled: false,
                    },
                );
            }
            2 => {
                e.interests.remove(&fd).ok_or(Errno::ENOENT)?;
            }
            3 => {
                let i = e.interests.get_mut(&fd).ok_or(Errno::ENOENT)?;
                *i = Interest {
                    events,
                    data,
                    reported: None,
                    disabled: false,
                };
            }
            _ => return Err(Errno::EINVAL),
        }
        Ok(())
    }

    fn epoll_take(&self, epfd: i32, out: &mut Vec<(u32, u64)>, max: usize) -> SysResult<usize> {
        const EPOLLET: u32 = 1 << 31;
        const EPOLLONESHOT: u32 = 1 << 30;
        out.clear();
        let Some(Object::Epoll(e)) = object(epfd) else {
            return Err(Errno::EBADF);
        };
        let interests: Vec<(i32, Interest)> =
            locked(&e).interests.iter().map(|(k, v)| (*k, *v)).collect();
        let mut updates = Vec::new();
        for (fd, i) in interests {
            if out.len() == max {
                break;
            }
            if i.disabled {
                continue;
            }
            let (ready, generation) = match object(fd) {
                Some(o) => ready_of(&o),
                None => {
                    let mut p = [PollEntry {
                        fd,
                        events: i.events as i16,
                        revents: 0,
                    }];
                    let _ = HostCore::poll(self, &mut p, Some(0));
                    let changes = self.net.changes_of(fd);
                    (p[0].revents, (changes, changes))
                }
            };
            let generation = (
                if i.events & POLLIN as u32 != 0 {
                    generation.0
                } else {
                    0
                },
                if i.events & POLLOUT as u32 != 0 {
                    generation.1
                } else {
                    0
                },
            );
            let ready = ready & (i.events as i16 | POLLERR | POLLHUP);
            if ready == 0 {
                if i.events & EPOLLET != 0 {
                    updates.push((fd, Some((generation, 0)), false));
                }
                continue;
            }
            if i.events & EPOLLET != 0 && i.reported == Some((generation, ready)) {
                continue;
            }
            out.push((ready as u16 as u32, i.data));
            let disable = i.events & EPOLLONESHOT != 0;
            let reported = (i.events & EPOLLET != 0).then_some((generation, ready));
            updates.push((fd, reported, disable));
        }
        let mut e = locked(&e);
        for (fd, reported, disable) in updates {
            if let Some(i) = e.interests.get_mut(&fd) {
                i.reported = reported;
                i.disabled |= disable;
            }
        }
        Ok(out.len())
    }

    fn io_splice(
        &self,
        fd_in: i32,
        off_in: Option<&mut u64>,
        fd_out: i32,
        off_out: Option<&mut u64>,
        len: usize,
        _flags: u32,
    ) -> SysResult<usize> {
        let o = object(fd_out).ok_or(Errno::EBADF)?;
        // A socket's bytes into a pipe.
        if let Some(waiting) = self.waiting_bytes(fd_in) {
            if waiting == 0 {
                return crate::net::HostNet::net_recvmsg(self, fd_in, 0, 0, 0).map(|(n, _)| n);
            }
            let (_, taken) = crate::net::HostNet::net_recvmsg(self, fd_in, len, 0, 0)?;
            return object_write(&o, &taken.data, None);
        }
        let i = object(fd_in).ok_or(Errno::EBADF)?;
        let in_pipe = matches!(i, Object::PipeRead(_));
        let out_pipe = matches!(o, Object::PipeWrite(_));
        if !in_pipe && !out_pipe {
            return Err(Errno::EINVAL);
        }
        if matches!(o, Object::Counter(_)) {
            return Err(Errno::EINVAL);
        }
        let room = match &o {
            Object::PipeWrite(p) => {
                let p = locked(p);
                if p.readers == 0 {
                    return Err(Errno::EPIPE);
                }
                p.room()
            }
            _ => usize::MAX,
        };
        if room == 0 {
            return Err(Errno::EAGAIN);
        }
        let mut buf = vec![0u8; len.min(room)];
        let n = object_read(&i, &mut buf, off_in.as_deref().copied())?;
        if n == 0 {
            return Ok(0);
        }
        let w = object_write(&o, &buf[..n], off_out.as_deref().copied())?;
        if let Some(off) = off_in {
            *off += w as u64;
        }
        if let Some(off) = off_out {
            *off += w as u64;
        }
        Ok(w)
    }

    fn io_tee(&self, fd_in: i32, fd_out: i32, len: usize, _flags: u32) -> SysResult<usize> {
        let (Some(Object::PipeRead(i)), Some(Object::PipeWrite(o))) =
            (object(fd_in), object(fd_out))
        else {
            return Err(Errno::EINVAL);
        };
        let bytes: Vec<u8> = {
            let i = locked(&i);
            if i.data.is_empty() {
                return if i.writers == 0 {
                    Ok(0)
                } else {
                    Err(Errno::EAGAIN)
                };
            }
            i.data.iter().copied().take(len).collect()
        };
        let mut o = locked(&o);
        if o.readers == 0 {
            return Err(Errno::EPIPE);
        }
        let n = bytes.len().min(o.room());
        if n == 0 {
            return Err(Errno::EAGAIN);
        }
        o.data.extend(&bytes[..n]);
        o.generation += 1;
        Ok(n)
    }

    fn io_sendfile(
        &self,
        out_fd: i32,
        in_fd: i32,
        offset: Option<&mut u64>,
        count: usize,
    ) -> SysResult<usize> {
        let i = object(in_fd).ok_or(Errno::EBADF)?;
        let o = object(out_fd).ok_or(Errno::EBADF)?;
        if matches!(o, Object::Counter(_)) {
            return Err(Errno::EINVAL);
        }
        let room = match &o {
            Object::PipeWrite(p) => locked(p).room(),
            _ => usize::MAX,
        };
        if room == 0 {
            return Err(Errno::EAGAIN);
        }
        let mut buf = vec![0u8; count.min(room)];
        let n = object_read(&i, &mut buf, offset.as_deref().copied())?;
        if n == 0 {
            return Ok(0);
        }
        let w = object_write(&o, &buf[..n], None)?;
        if let Some(off) = offset {
            *off += w as u64;
        } else if w < n
            && let Object::File(f) = &i
        {
            *locked(&f.pos) -= (n - w) as u64;
        }
        Ok(w)
    }

    fn io_copy_file_range(
        &self,
        fd_in: i32,
        off_in: Option<&mut u64>,
        fd_out: i32,
        off_out: Option<&mut u64>,
        len: usize,
    ) -> SysResult<usize> {
        let (Some(i @ Object::File(_)), Some(o @ Object::File(_))) =
            (object(fd_in), object(fd_out))
        else {
            return Err(Errno::EINVAL);
        };
        let mut buf = vec![0u8; len];
        let n = object_read(&i, &mut buf, off_in.as_deref().copied())?;
        let w = object_write(&o, &buf[..n], off_out.as_deref().copied())?;
        if let Some(off) = off_in {
            *off += w as u64;
        }
        if let Some(off) = off_out {
            *off += w as u64;
        }
        Ok(w)
    }

    fn inotify_init(&self) -> SysResult<i32> {
        Ok(add(Object::Inotify(Arc::new(Mutex::new(Inotify {
            next_wd: 1,
            ..Inotify::default()
        })))))
    }

    fn inotify_add_watch(&self, ifd: i32, target: i32, mask: u32) -> SysResult<i32> {
        let Some(Object::Inotify(i)) = object(ifd) else {
            return Err(Errno::EINVAL);
        };
        let mut i = locked(&i);
        if let Some((&wd, _)) = i.watches.iter().find(|(_, (t, _))| *t == target) {
            i.watches.insert(wd, (target, mask));
            return Ok(wd);
        }
        let wd = i.next_wd;
        i.next_wd += 1;
        i.watches.insert(wd, (target, mask));
        Ok(wd)
    }

    fn mirror_make(&self, path: &[u8], entries: Option<&[Vec<u8>]>) -> SysResult<i32> {
        locked(&self.io.mirrors).push(MirrorLog::Made(path.to_vec(), entries.map(<[_]>::to_vec)));
        self.io_eventfd(0, false)
    }

    fn mirror_open(&self, path: &[u8], flags: u32) -> SysResult<i32> {
        locked(&self.io.mirrors).push(MirrorLog::Opened(path.to_vec(), flags));
        self.io_eventfd(0, false)
    }

    fn mirror_remove(&self, path: &[u8]) {
        locked(&self.io.mirrors).push(MirrorLog::Removed(path.to_vec()));
    }

    fn inotify_rm_watch(&self, ifd: i32, wd: i32) -> SysResult<()> {
        let Some(Object::Inotify(i)) = object(ifd) else {
            return Err(Errno::EINVAL);
        };
        locked(&i)
            .watches
            .remove(&wd)
            .map(|_| ())
            .ok_or(Errno::EINVAL)
    }

    fn io_fcntl(&self, fd: i32, cmd: u32, arg: u64) -> SysResult<i64> {
        // The status of any number: a descriptor from outside need not be the registry's.
        match cmd {
            3 => return Ok(i64::from(self.io.real_status(fd))),
            4 => {
                self.io.set_real_status(fd, arg as u32);
                return Ok(0);
            }
            _ => {}
        }
        let o = object(fd).ok_or(Errno::EBADF)?;
        match (cmd, &o) {
            (1031, Object::PipeRead(_) | Object::PipeWrite(_)) => {
                Ok(arg.max(4096).next_power_of_two() as i64)
            }
            (1032, Object::PipeRead(_) | Object::PipeWrite(_)) => Ok(PIPE_CAPACITY as i64),
            (1033 | 1034, Object::File(_)) => Ok(0),
            _ => Err(Errno::EINVAL),
        }
    }

    fn io_setlk(&self, fd: i32, write: Option<bool>, start: u64, end: u64) -> SysResult<()> {
        if self.io.no_record_locks.load(Ordering::Relaxed) {
            return Err(Errno::ENOLCK);
        }
        locked(&self.io.asked_locks).push((fd, write, start, end));
        if let Some(write) = write
            && self.io.outside_lock(fd, write, start, end).is_some()
        {
            return Err(Errno::EAGAIN);
        }
        Ok(())
    }

    fn io_getlk(
        &self,
        fd: i32,
        write: bool,
        start: u64,
        end: u64,
    ) -> SysResult<Option<(bool, u64, u64)>> {
        if self.io.no_record_locks.load(Ordering::Relaxed) {
            return Err(Errno::ENOLCK);
        }
        Ok(self.io.outside_lock(fd, write, start, end))
    }

    fn io_flock(&self, fd: i32, op: u32) -> SysResult<()> {
        static HELD: LazyLock<Mutex<HashMap<usize, i32>>> =
            LazyLock::new(|| Mutex::new(HashMap::new()));
        let Some(Object::File(f)) = object(fd) else {
            return Err(Errno::EBADF);
        };
        let key = Arc::as_ptr(&f.bytes) as usize;
        let mut held = locked(&HELD);
        match op & !4 {
            8 => {
                if held.get(&key) == Some(&fd) {
                    held.remove(&key);
                }
                Ok(())
            }
            _ => match held.get(&key) {
                Some(&owner) if owner != fd => Err(Errno::EAGAIN),
                _ => {
                    held.insert(key, fd);
                    Ok(())
                }
            },
        }
    }

    fn io_ftruncate(&self, fd: i32, len: i64) -> SysResult<()> {
        let Some(Object::File(f)) = object(fd) else {
            return Err(Errno::EINVAL);
        };
        locked(&f.bytes).data.resize(len as usize, 0);
        Ok(())
    }

    fn io_fallocate(&self, fd: i32, mode: u32, offset: i64, len: i64) -> SysResult<()> {
        let Some(Object::File(f)) = object(fd) else {
            return Err(Errno::ENODEV);
        };
        let mut b = locked(&f.bytes);
        let end = (offset + len) as usize;
        if mode & 1 == 0 && b.data.len() < end {
            b.data.resize(end, 0);
        }
        Ok(())
    }

    fn io_fadvise(&self, fd: i32, _offset: i64, len: i64, advice: u32) -> SysResult<()> {
        object(fd).ok_or(Errno::EBADF)?;
        if len < 0 || advice > 5 {
            return Err(Errno::EINVAL);
        }
        Ok(())
    }

    fn guest_net(&self, name: &[u8]) -> SysResult<Vec<u8>> {
        match name {
            b"tcp" => Ok(b"  sl  local_address rem_address   st\n".to_vec()),
            b"unix" => Ok(b"Num       RefCount Protocol Flags    Type St Inode Path\n".to_vec()),
            _ => Ok(Vec::new()),
        }
    }

    /// The attribute flags and `fsxattr` of any descriptor, kept by number; the immutable and
    /// append-only flags `EPERM`, as a guest whose caller lacks `CAP_LINUX_IMMUTABLE`; an extent
    /// map of one extent of 4,096 bytes.
    fn io_ioctl(&self, fd: i32, request: u32, arg: &mut [u8]) -> SysResult<i64> {
        use crate::io::fileioctl::{
            FS_IOC_FIEMAP, FS_IOC_FSGETXATTR, FS_IOC_FSSETXATTR, FS_IOC_GETFLAGS, FS_IOC_SETFLAGS,
        };
        let mut attrs = locked(&ATTRS);
        let entry = attrs.entry(fd).or_insert_with(|| (0, [0u8; 28]));
        match request {
            FS_IOC_GETFLAGS => arg[..4].copy_from_slice(&entry.0.to_ne_bytes()),
            FS_IOC_SETFLAGS => {
                let flags = u32::from_ne_bytes([arg[0], arg[1], arg[2], arg[3]]);
                if flags & 0x30 != 0 {
                    return Err(Errno::EPERM);
                }
                entry.0 = flags;
            }
            FS_IOC_FSGETXATTR => arg[..28].copy_from_slice(&entry.1),
            FS_IOC_FSSETXATTR => entry.1.copy_from_slice(&arg[..28]),
            FS_IOC_FIEMAP => {
                arg[20..24].copy_from_slice(&1u32.to_ne_bytes());
                if arg.len() >= 32 + 56 {
                    arg[32 + 8..32 + 16].copy_from_slice(&4096u64.to_ne_bytes());
                    arg[32 + 16..32 + 24].copy_from_slice(&4096u64.to_ne_bytes());
                    arg[32 + 40..32 + 44].copy_from_slice(&1u32.to_ne_bytes());
                }
            }
            _ => return Err(Errno::ENOTTY),
        }
        Ok(0)
    }

    fn io_sync_file_range(
        &self,
        fd: i32,
        _offset: i64,
        _nbytes: i64,
        _flags: u32,
    ) -> SysResult<()> {
        object(fd).map(|_| ()).ok_or(Errno::EBADF)
    }

    /// A guest with CPUs 0 and 1 (`online` and `cpu0/topology/core_id`), no NUMA nodes, and a
    /// cgroup of `memory.max`, `cpu.max` and a child directory.
    fn guest_sys(&self, tree: crate::io::SysTree, path: &[u8]) -> SysResult<crate::io::GuestSys> {
        use crate::io::{GuestSys, SysTree};
        if tree == SysTree::Cgroup && self.io.no_cgroup.load(Ordering::Relaxed) {
            return Err(Errno::ENOENT);
        }
        let dir = |names: &[(&str, bool)]| {
            GuestSys::Dir(
                names
                    .iter()
                    .map(|(n, d)| (n.as_bytes().to_vec(), *d))
                    .collect(),
            )
        };
        Ok(match (tree, path) {
            (SysTree::Cpu, b"") => dir(&[("online", false), ("cpu0", true), ("cpu1", true)]),
            (SysTree::Cpu, b"online") => GuestSys::File(b"0-1\n".to_vec()),
            (SysTree::Cpu, b"cpu0" | b"cpu1") => dir(&[("topology", true)]),
            (SysTree::Cpu, b"cpu0/topology") => dir(&[("core_id", false)]),
            (SysTree::Cpu, b"cpu0/topology/core_id") => GuestSys::File(b"0\n".to_vec()),
            (SysTree::Cgroup, b"") => {
                dir(&[("memory.max", false), ("cpu.max", false), ("child", true)])
            }
            (SysTree::Cgroup, b"memory.max") => GuestSys::File(b"max\n".to_vec()),
            (SysTree::Cgroup, b"cpu.max") => GuestSys::File(b"max 100000\n".to_vec()),
            (SysTree::Cgroup, b"child") => dir(&[]),
            _ => return Err(Errno::ENOENT),
        })
    }

    fn guest_proc(&self, name: &[u8]) -> SysResult<Vec<u8>> {
        Ok(match name {
            b"loadavg" => b"0.25 0.50 0.75 1/100 999\n".to_vec(),
            b"meminfo" => b"MemTotal:        1024000 kB\n".to_vec(),
            b"sys/kernel/threads-max" => b"1000\n".to_vec(),
            b"sys/fs/file-max" => b"9223372036854775807\n".to_vec(),
            b"sys/net/core/somaxconn" => b"4096\n".to_vec(),
            b"sys/net/ipv4/conf" | b"sys/net/ipv4/conf/all" => return Err(Errno::EISDIR),
            b"pressure/cpu" => b"some avg10=0.00 avg60=0.00 avg300=0.00 total=0\n".to_vec(),
            b"pressure/io" | b"pressure/memory" => b"some avg10=0.00\nfull avg10=0.00\n".to_vec(),
            b"pressure/irq" => return Err(Errno::ENOENT),
            _ => Vec::new(),
        })
    }

    fn io_random(&self, buf: &mut [u8]) -> SysResult<usize> {
        for b in buf.iter_mut() {
            let mut x = RANDOM.load(Ordering::Relaxed);
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            RANDOM.store(x, Ordering::Relaxed);
            *b = x as u8;
        }
        Ok(buf.len())
    }
}

impl SpaceIo for TestSpace {
    /// A number of the registry is served against its object; any other number, on a space whose
    /// direct socket requests reach a host, is that host's socket: `IO_WRITE` gathers the ranges
    /// and sends them with `MSG_DONTWAIT`, `IO_READ` receives into them. Every request is logged
    /// under its number.
    fn io(&self, op: u32, fd: i32, ranges: &[(u64, u64)], offset: u64) -> SysResult<u64> {
        let total: u64 = ranges.iter().map(|r| r.1).sum();
        let answer = match object(fd) {
            Some(object) => self.object_io(&object, op, ranges, offset),
            None => match self.socket_host() {
                Some(host) => self.socket_io(&*host, op, fd, ranges, offset),
                None => Err(Errno::EBADF),
            },
        };
        self.log_request(fd, super::RequestOp::Io(op), total, answer);
        answer
    }

    fn net_send(
        &self,
        fd: i32,
        ranges: &[(u64, u64)],
        name: &[u8],
        control: &[u8],
        flags: i32,
    ) -> Option<SysResult<u64>> {
        let host = self.socket_host()?;
        let send = || {
            let mut data = Vec::new();
            for &(addr, len) in ranges {
                let start = data.len();
                data.resize(start + len as usize, 0);
                SpaceCore::read(self, addr, &mut data[start..])?;
            }
            let msg = crate::net::OutMsg {
                name: (!name.is_empty()).then_some(name),
                data: &data,
                control,
                flags,
            };
            host.send_msg(fd, &msg).map(|n| n as u64)
        };
        let answer = send();
        let total: u64 = ranges.iter().map(|r| r.1).sum();
        self.log_request(fd, super::RequestOp::Send, total, answer);
        Some(answer)
    }

    fn net_recv(
        &self,
        fd: i32,
        ranges: &[(u64, u64)],
        name: &mut [u8],
        control: &mut [u8],
        flags: i32,
    ) -> Option<SysResult<crate::io::Received>> {
        let host = self.socket_host()?;
        let total: u64 = ranges.iter().map(|r| r.1).sum();
        let mut recv = || {
            let room = self.room_for(&*host, fd, ranges)?;
            let (n, m) = host.recv_msg(fd, room, control.len(), flags)?;
            let mut done = 0usize;
            for &(addr, len) in ranges {
                if done >= m.data.len() {
                    break;
                }
                let k = (len as usize).min(m.data.len() - done);
                SpaceCore::write(self, addr, &m.data[done..done + k])?;
                done += k;
            }
            let named = m.name.len().min(name.len());
            name[..named].copy_from_slice(&m.name[..named]);
            let controlled = m.control.len().min(control.len());
            control[..controlled].copy_from_slice(&m.control[..controlled]);
            Ok(crate::io::Received {
                bytes: n as u64,
                name_len: m.name.len() as u32,
                control_len: controlled as u32,
                msg_flags: m.flags,
            })
        };
        let answer = recv();
        self.log_request(
            fd,
            super::RequestOp::Recv,
            total,
            answer.as_ref().map(|r| r.bytes).map_err(|e| *e),
        );
        Some(answer)
    }
}

/// `MSG_DONTWAIT`: a socket's `IO` request never waits.
const MSG_DONTWAIT: i32 = 0x40;

impl TestSpace {
    /// The bytes a receive of socket number `fd` asks for: those of `ranges`; of a stream, which
    /// gives what fits before memory that faults and keeps the rest, those before the first that
    /// no write reaches.
    fn room_for(
        &self,
        host: &dyn super::SocketHost,
        fd: i32,
        ranges: &[(u64, u64)],
    ) -> SysResult<usize> {
        let mut room = 0;
        for &(addr, len) in ranges {
            let bad = match host.is_stream(fd) {
                true => (0..len).find(|&i| self.write_faults(addr + i, 1)),
                false => None,
            };
            room += bad.unwrap_or(len) as usize;
            if bad.is_some() {
                return if room == 0 {
                    Err(Errno::EFAULT)
                } else {
                    Ok(room)
                };
            }
        }
        Ok(room)
    }

    /// An `IO` request against a registry object.
    fn object_io(
        &self,
        object: &Object,
        op: u32,
        ranges: &[(u64, u64)],
        offset: u64,
    ) -> SysResult<u64> {
        let total: u64 = ranges.iter().map(|r| r.1).sum();
        let positioned = matches!(op, IO_PREAD | IO_PWRITE);
        // The switcher refuses an offset on a request that is not positioned.
        if !positioned && offset != 0 {
            return Err(Errno::EINVAL);
        }
        let at = positioned.then_some(offset);
        match op {
            IO_READ | IO_PREAD => {
                let mut buf = vec![0u8; total as usize];
                let n = object_read(object, &mut buf, at)?;
                self.scatter(ranges, &buf[..n])?;
                Ok(n as u64)
            }
            IO_WRITE | IO_PWRITE => {
                let buf = self.gather(ranges)?;
                object_write(object, &buf, at).map(|n| n as u64)
            }
            _ => Err(Errno::EINVAL),
        }
    }

    /// An `IO` request against a socket of the host the space's socket requests reach: a socket
    /// has no position.
    fn socket_io(
        &self,
        host: &dyn super::SocketHost,
        op: u32,
        fd: i32,
        ranges: &[(u64, u64)],
        offset: u64,
    ) -> SysResult<u64> {
        match op {
            IO_PREAD | IO_PWRITE => Err(Errno::ESPIPE),
            _ if offset != 0 => Err(Errno::EINVAL),
            IO_WRITE => {
                let data = self.gather(ranges)?;
                let msg = crate::net::OutMsg {
                    name: None,
                    data: &data,
                    control: &[],
                    flags: MSG_DONTWAIT,
                };
                host.send_msg(fd, &msg).map(|n| n as u64)
            }
            IO_READ => {
                let room = self.room_for(host, fd, ranges)?;
                let (n, m) = host.recv_msg(fd, room, 0, MSG_DONTWAIT)?;
                self.scatter(ranges, &m.data)?;
                Ok(n as u64)
            }
            _ => Err(Errno::EINVAL),
        }
    }

    /// The bytes of the ranges, in order.
    fn gather(&self, ranges: &[(u64, u64)]) -> SysResult<Vec<u8>> {
        let total: u64 = ranges.iter().map(|r| r.1).sum();
        let mut buf = Vec::with_capacity(total as usize);
        for &(addr, len) in ranges {
            let start = buf.len();
            buf.resize(start + len as usize, 0);
            SpaceCore::read(self, addr, &mut buf[start..])?;
        }
        Ok(buf)
    }

    /// Writes `data` over the ranges, in order, until it ends.
    fn scatter(&self, ranges: &[(u64, u64)], data: &[u8]) -> SysResult<()> {
        let mut done = 0usize;
        for &(addr, len) in ranges {
            if done == data.len() {
                break;
            }
            let k = (len as usize).min(data.len() - done);
            SpaceCore::write(self, addr, &data[done..done + k])?;
            done += k;
        }
        Ok(())
    }
}

/// Installs a real registry object of `kind` with `status` in the context's table; answers its
/// number.
pub fn install_real(ctx: &mut ThreadContext, raw: i32, kind: FileKind, status: u32) -> i32 {
    let host = Arc::clone(ctx.kernel.host());
    let file = crate::io::file::real_file(crate::platform::HostFd::new(raw, host), kind, status);
    crate::io::file::install(ctx, &file, false).unwrap_or_else(|e| panic!("install: {e}"))
}

/// A kernel over a test host and a context of a made process.
pub fn io_world() -> (super::World, ThreadContext) {
    let world = super::World::new();
    let ctx = world.context();
    (world, ctx)
}

/// Serves call `nr` with `args` through the kernel's table, as a handler answers it.
pub fn call(ctx: &mut ThreadContext, nr: u32, args: &[u64]) -> SysResult<u64> {
    let mut regs = [0u64; 6];
    regs[..args.len()].copy_from_slice(args);
    ctx.regs.set_args(regs);
    ctx.call.nr = u64::from(nr);
    crate::sys::dispatch(ctx, u64::from(nr))
}

/// Writes application memory of a context.
pub fn poke(ctx: &ThreadContext, addr: u64, bytes: &[u8]) {
    SpaceCore::write(&*ctx.space, addr, bytes).unwrap_or_else(|e| panic!("poke: {e}"));
}

/// Reads application memory of a context.
pub fn peek(ctx: &ThreadContext, addr: u64, len: usize) -> Vec<u8> {
    let mut b = vec![0u8; len];
    SpaceCore::read(&*ctx.space, addr, &mut b).unwrap_or_else(|e| panic!("peek: {e}"));
    b
}

/// Reads a native `i32` of application memory.
pub fn peek_i32(ctx: &ThreadContext, addr: u64) -> i32 {
    let b = peek(ctx, addr, 4);
    i32::from_ne_bytes([b[0], b[1], b[2], b[3]])
}

/// Makes a pipe through `pipe2`; answers its two numbers.
pub fn make_pipe(ctx: &mut ThreadContext, flags: u32) -> (i32, i32) {
    const AT: u64 = 0x7000_0000;
    call(ctx, crate::sys::nr::PIPE2, &[AT, u64::from(flags)])
        .unwrap_or_else(|e| panic!("pipe2: {e}"));
    (peek_i32(ctx, AT), peek_i32(ctx, AT + 4))
}

/// Opens a node of a sentry tree as the view would and installs it; answers its number.
pub fn open_tree(
    ctx: &mut ThreadContext,
    tree: crate::fs::trees::Tree,
    inner: &[u8],
    flags: u32,
) -> SysResult<i32> {
    let file = crate::pseudo::trees::open(ctx, tree, inner, flags)?;
    crate::io::file::install(ctx, &file, false)
}

#[cfg(test)]
#[path = "io.test.rs"]
mod tests;
