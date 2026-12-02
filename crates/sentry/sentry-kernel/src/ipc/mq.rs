//! POSIX message queues: each namespace's directory of queues, the queues with their eventfds,
//! the charge of each real user, and notification.

use std::any::Any;
use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use super::ns::{IpcNamespace, Shared, get_i64, put_i64};
use super::{Waiters, namespace, read_mem, wake, write_mem};
use crate::context::ThreadContext;
use crate::fs::fd::{self as fds, FileKind, FileObject, OpenFile, OpenFileInit};
use crate::fs::types::FileId;
use crate::lock::Lock;
use crate::platform::{CLOCK_REALTIME, Errno, Host, HostFd, SysResult, monotonic_ns};
use crate::signals::{self, SI_MESGQ, SigInfo};
use crate::task::cred::{CAP_DAC_OVERRIDE, CAP_DAC_READ_SEARCH, CAP_FOWNER, CAP_SYS_RESOURCE};
use crate::task::rlimit::RLIMIT_MSGQUEUE;
use crate::task::{Credentials, Process, Thread};
use crate::wait::{Deadline, WaitEnd, Watch};

/// Queues of one namespace without `CAP_SYS_RESOURCE`.
pub const QUEUES_MAX: usize = 256;
pub const MSG_DEFAULT: i64 = 10;
pub const MSG_MAX: i64 = 10;
pub const MSGSIZE_DEFAULT: i64 = 8192;
pub const MSGSIZE_MAX: i64 = 8192;
/// The bounds with `CAP_SYS_RESOURCE`.
pub const HARD_MSGMAX: i64 = 65_536;
pub const HARD_MSGSIZEMAX: i64 = 16 << 20;
/// Priorities are below this.
pub const PRIO_MAX: u32 = 32_768;
/// The longest name.
pub const NAME_MAX: usize = 255;
/// The size of `struct mq_attr`.
pub const ATTR_SIZE: usize = 64;
/// The size of `struct sigevent`.
pub const SIGEVENT_SIZE: usize = 64;
/// The kernel's record of each message and each priority node, as the charge counts them.
const MSG_RECORD: i64 = 48;
const NODE_RECORD: i64 = 48;

pub const SIGEV_SIGNAL: i32 = 0;
pub const SIGEV_NONE: i32 = 1;
pub const SIGEV_THREAD: i32 = 2;

/// The eventfd count of a full queue: not writable.
pub const FULL_COUNT: u64 = u64::MAX - 1;

/// A queue's attributes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attr {
    pub flags: i64,
    pub maxmsg: i64,
    pub msgsize: i64,
    pub curmsgs: i64,
}

impl Attr {
    pub fn parse(b: &[u8]) -> Attr {
        Attr {
            flags: get_i64(b, 0),
            maxmsg: get_i64(b, 8),
            msgsize: get_i64(b, 16),
            curmsgs: get_i64(b, 24),
        }
    }

    pub fn encode(&self) -> [u8; ATTR_SIZE] {
        let mut out = [0u8; ATTR_SIZE];
        put_i64(&mut out, 0, self.flags);
        put_i64(&mut out, 8, self.maxmsg);
        put_i64(&mut out, 16, self.msgsize);
        put_i64(&mut out, 24, self.curmsgs);
        out
    }
}

/// How a send or a receive waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blocking {
    pub nonblock: bool,
    pub deadline: Option<Deadline>,
}

/// A send or a receive that does not wait.
pub const NOWAIT: Blocking = Blocking {
    nonblock: true,
    deadline: None,
};

/// A notification registration.
#[derive(Clone, Debug)]
pub struct Registration {
    pub owner: Weak<Process>,
    /// The owner's count of execs at the registration.
    pub exec_count: u64,
    pub kind: i32,
    pub signo: u32,
    pub value: u64,
}

/// A signal a queue owes, sent after its lock is free.
#[derive(Clone, Debug)]
pub struct Notice {
    pub to: Arc<Process>,
    pub signo: u32,
    pub value: u64,
    /// The sender's table ID and real uid.
    pub pid: i32,
    pub uid: u32,
}

#[derive(Debug, Default)]
struct MqState {
    /// By priority, first in first out within one.
    messages: BTreeMap<u32, VecDeque<Vec<u8>>>,
    count: i64,
    bytes: u64,
    notify: Option<Registration>,
    /// Threads waiting to receive.
    receivers: usize,
    waiters: Waiters,
}

/// One queue.
pub struct MqQueue {
    pub uid: u32,
    pub gid: u32,
    pub mode: u16,
    pub maxmsg: i64,
    pub msgsize: i64,
    charge: u64,
    charged_uid: u32,
    shared: Arc<Shared>,
    live: Arc<AtomicUsize>,
    state: Lock<MqState>,
    /// 0 empty, 1 not empty, [`FULL_COUNT`] full.
    eventfd: Option<HostFd>,
}

impl MqQueue {
    /// The queue's eventfd, for polls.
    pub fn eventfd(&self) -> Option<&HostFd> {
        self.eventfd.as_ref()
    }

    /// The attributes with the current count, and `flags` of the file.
    pub fn attr(&self, flags: i64) -> Attr {
        Attr {
            flags,
            maxmsg: self.maxmsg,
            msgsize: self.msgsize,
            curmsgs: self.state.lock().count,
        }
    }

    /// The status line a read of the queue's file gives.
    pub fn status(&self, reader_pid: impl Fn(&Process) -> i32) -> Vec<u8> {
        let s = self.state.lock();
        let (notify, signo, pid) = match &s.notify {
            Some(r) => {
                let pid = r.owner.upgrade().map_or(0, |p| reader_pid(&p));
                (
                    r.kind,
                    if r.kind == SIGEV_SIGNAL { r.signo } else { 0 },
                    pid,
                )
            }
            None => (0, 0, 0),
        };
        format!(
            "QSIZE:{:<10} NOTIFY:{:<5} SIGNO:{:<5} NOTIFY_PID:{:<6}\n",
            s.bytes, notify, signo, pid
        )
        .into_bytes()
    }

    fn set_eventfd(&self, host: &dyn Host, s: &MqState) {
        let Some(fd) = &self.eventfd else {
            return;
        };
        let want = if s.count == 0 {
            0
        } else if s.count >= self.maxmsg {
            FULL_COUNT
        } else {
            1
        };
        let mut buf = [0u8; 8];
        let _ = host.read(fd.raw(), &mut buf);
        if want != 0 {
            let _ = host.write(fd.raw(), &want.to_ne_bytes());
        }
    }

    /// Sends a message: a message above the queue's size `EMSGSIZE`; a full queue `EAGAIN` when
    /// non-blocking, else a wait (`ETIMEDOUT`, `ERESTARTSYS`). Answers a notice owed.
    pub fn send(
        &self,
        thread: &Arc<Thread>,
        host: &Arc<dyn Host>,
        sender: (i32, u32),
        data: Vec<u8>,
        prio: u32,
        how: Blocking,
    ) -> SysResult<Option<Notice>> {
        let Blocking { nonblock, deadline } = how;
        if data.len() as i64 > self.msgsize {
            return Err(Errno::EMSGSIZE);
        }
        let mut data = Some(data);
        let mut woken = Vec::new();
        let mut notice = None;
        let got = thread.block_until(host, deadline, Watch::Park, |_| {
            let mut s = self.state.lock();
            if s.count < self.maxmsg {
                let d = data.take().unwrap_or_default();
                s.bytes += d.len() as u64;
                s.messages.entry(prio).or_default().push_back(d);
                s.count += 1;
                if s.count == 1 && s.receivers == 0 {
                    notice = take_notice(&mut s, sender);
                }
                self.set_eventfd(&**host, &s);
                woken = s.waiters.take();
                return Some(Ok(()));
            }
            if nonblock {
                return Some(Err(Errno::EAGAIN));
            }
            s.waiters.add(thread);
            None
        });
        self.state.lock().waiters.remove(thread);
        wake(&**host, woken);
        match got {
            Ok(Ok(())) => Ok(notice),
            Ok(Err(e)) => Err(e),
            Err(WaitEnd::Interrupted) => Err(Errno::ERESTARTSYS),
            Err(WaitEnd::Timeout) => Err(Errno::ETIMEDOUT),
            Err(WaitEnd::Error(e)) => Err(e),
        }
    }

    /// Receives the oldest message of the highest priority: a buffer below the queue's size
    /// `EMSGSIZE`; an empty queue `EAGAIN` when non-blocking, else a wait.
    pub fn receive(
        &self,
        thread: &Arc<Thread>,
        host: &Arc<dyn Host>,
        len: u64,
        how: Blocking,
    ) -> SysResult<(Vec<u8>, u32)> {
        let Blocking { nonblock, deadline } = how;
        if (len as i64) < self.msgsize {
            return Err(Errno::EMSGSIZE);
        }
        let mut woken = Vec::new();
        let mut waiting = false;
        let got = thread.block_until(host, deadline, Watch::Park, |_| {
            let mut s = self.state.lock();
            if let Some(mut entry) = s.messages.last_entry() {
                let prio = *entry.key();
                let m = entry.get_mut().pop_front().unwrap_or_default();
                if entry.get().is_empty() {
                    entry.remove();
                }
                s.count -= 1;
                s.bytes -= m.len() as u64;
                if waiting {
                    s.receivers -= 1;
                    waiting = false;
                }
                self.set_eventfd(&**host, &s);
                woken = s.waiters.take();
                return Some(Ok((m, prio)));
            }
            if nonblock {
                return Some(Err(Errno::EAGAIN));
            }
            if !waiting {
                s.receivers += 1;
                waiting = true;
            }
            s.waiters.add(thread);
            None
        });
        {
            let mut s = self.state.lock();
            s.waiters.remove(thread);
            if waiting {
                s.receivers -= 1;
            }
        }
        wake(&**host, woken);
        match got {
            Ok(r) => r,
            Err(WaitEnd::Interrupted) => Err(Errno::ERESTARTSYS),
            Err(WaitEnd::Timeout) => Err(Errno::ETIMEDOUT),
            Err(WaitEnd::Error(e)) => Err(e),
        }
    }

    /// `mq_notify` of `process`: a registration of an ended owner (or of an owner that took a
    /// new image) is pruned; a second registration `EBUSY`; `None` removes the caller's own.
    pub fn notify(&self, process: &Arc<Process>, reg: Option<Registration>) -> SysResult<()> {
        let mut s = self.state.lock();
        if let Some(old) = &s.notify {
            let live = old
                .owner
                .upgrade()
                .filter(|p| p.exec_count() == old.exec_count && p.state.lock().zombie.is_none());
            if live.is_none() {
                s.notify = None;
            }
        }
        match reg {
            None => {
                if s.notify
                    .as_ref()
                    .is_some_and(|r| r.owner.as_ptr() == Arc::as_ptr(process))
                {
                    s.notify = None;
                }
                Ok(())
            }
            Some(r) => {
                if s.notify.is_some() {
                    return Err(Errno::EBUSY);
                }
                s.notify = Some(r);
                Ok(())
            }
        }
    }

    /// An end of a descriptor of the queue by `process` ends its registration.
    pub fn descriptor_ended(&self, process: &Process) {
        let mut s = self.state.lock();
        if s.notify
            .as_ref()
            .is_some_and(|r| std::ptr::eq(r.owner.as_ptr(), process))
        {
            s.notify = None;
        }
    }

    /// Messages queued now.
    pub fn count(&self) -> i64 {
        self.state.lock().count
    }
}

fn take_notice(s: &mut MqState, sender: (i32, u32)) -> Option<Notice> {
    let r = s.notify.take()?;
    let to = r.owner.upgrade()?;
    if to.exec_count() != r.exec_count || r.kind == SIGEV_NONE || r.signo == 0 {
        return None;
    }
    Some(Notice {
        to,
        signo: r.signo,
        value: r.value,
        pid: sender.0,
        uid: sender.1,
    })
}

impl Drop for MqQueue {
    fn drop(&mut self) {
        let mut charges = self.shared.mq_charges.lock();
        if let Some(c) = charges.get_mut(&self.charged_uid) {
            *c = c.saturating_sub(self.charge);
            if *c == 0 {
                charges.remove(&self.charged_uid);
            }
        }
        self.live.fetch_sub(1, Ordering::AcqRel);
    }
}

impl fmt::Debug for MqQueue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MqQueue")
            .field("maxmsg", &self.maxmsg)
            .field("msgsize", &self.msgsize)
            .finish()
    }
}

/// The checks of a queue name: `.`, `..` or with `/` `EACCES`; above 255 bytes `ENAMETOOLONG`;
/// not UTF-8 `EINVAL` (`missing` for `mq_unlink`, which answers `ENOENT` there).
pub fn check_name(name: &[u8], not_utf8: Errno) -> SysResult<()> {
    if name.is_empty() {
        return Err(Errno::ENOENT);
    }
    if name == b"." || name == b".." || name.contains(&b'/') {
        return Err(Errno::EACCES);
    }
    if name.len() > NAME_MAX {
        return Err(Errno::ENAMETOOLONG);
    }
    if std::str::from_utf8(name).is_err() {
        return Err(not_utf8);
    }
    Ok(())
}

/// The bytes a queue charges to its real user.
pub fn charge_of(maxmsg: i64, msgsize: i64) -> u64 {
    let tree = maxmsg * MSG_RECORD + maxmsg.min(HARD_MSGMAX) * NODE_RECORD;
    (tree + maxmsg * msgsize) as u64
}

/// What an open asks.
#[derive(Clone, Copy, Debug)]
pub struct OpenRequest<'a> {
    pub name: &'a [u8],
    pub oflag: i32,
    pub mode: u32,
    pub umask: u32,
    pub attr: Option<Attr>,
    /// The soft `RLIMIT_MSGQUEUE`.
    pub limit: u64,
}

pub const O_ACCMODE: i32 = 3;
pub const O_RDONLY: i32 = 0;
pub const O_WRONLY: i32 = 1;
pub const O_RDWR: i32 = 2;
pub const O_CREAT: i32 = 0o100;
pub const O_EXCL: i32 = 0o200;
pub const O_NONBLOCK: i32 = 0o4000;

/// A namespace's directory of queues.
#[derive(Debug, Default)]
pub struct MqDir {
    queues: BTreeMap<Vec<u8>, Arc<MqQueue>>,
    live: Arc<AtomicUsize>,
}

impl MqDir {
    /// Gives back what the namespace's queues hold at its end: the queues still open keep their
    /// charge until their last descriptor.
    pub fn give_back(&mut self, _shared: &Shared) {
        self.queues.clear();
    }

    /// The names, for a listing.
    pub fn names(&self) -> Vec<Vec<u8>> {
        self.queues.keys().cloned().collect()
    }

    pub fn get(&self, name: &[u8]) -> Option<Arc<MqQueue>> {
        self.queues.get(name).cloned()
    }
}

/// `mq_open` after the name checks: an existing queue with `O_CREAT | O_EXCL` `EEXIST`, an access
/// mode of 3 `EINVAL`, the access check `EACCES`; a new one without `O_CREAT` `ENOENT`, past the
/// namespace's 256 queues `ENOSPC`, attributes out of bounds `EINVAL`, a charge past the real
/// user's `RLIMIT_MSGQUEUE` `EMFILE`.
pub fn open(
    ns: &IpcNamespace,
    host: &Arc<dyn Host>,
    creds: &Credentials,
    req: OpenRequest<'_>,
) -> SysResult<Arc<MqQueue>> {
    let mut dir = ns.mq.lock();
    if let Some(q) = dir.queues.get(req.name) {
        if req.oflag & (O_CREAT | O_EXCL) == O_CREAT | O_EXCL {
            return Err(Errno::EEXIST);
        }
        let acc = req.oflag & O_ACCMODE;
        if acc == O_ACCMODE {
            return Err(Errno::EINVAL);
        }
        let want = match acc {
            O_RDONLY => 4,
            O_WRONLY => 2,
            _ => 6,
        };
        if !may_access(creds, q.uid, q.gid, q.mode, want) {
            return Err(Errno::EACCES);
        }
        return Ok(Arc::clone(q));
    }
    if req.oflag & O_CREAT == 0 {
        return Err(Errno::ENOENT);
    }
    let resource = creds.has(CAP_SYS_RESOURCE);
    let live = Arc::clone(&dir.live);
    live.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
        (n < QUEUES_MAX || resource).then_some(n + 1)
    })
    .map_err(|_| Errno::ENOSPC)?;
    let give_back = |e: Errno| {
        live.fetch_sub(1, Ordering::AcqRel);
        e
    };
    let (maxmsg, msgsize) = match req.attr {
        None => (MSG_DEFAULT, MSGSIZE_DEFAULT),
        Some(a) => {
            let (mm, ms) = if resource {
                (HARD_MSGMAX, HARD_MSGSIZEMAX)
            } else {
                (MSG_MAX, MSGSIZE_MAX)
            };
            if a.maxmsg <= 0 || a.msgsize <= 0 || a.maxmsg > mm || a.msgsize > ms {
                return Err(give_back(Errno::EINVAL));
            }
            (a.maxmsg, a.msgsize)
        }
    };
    let charge = charge_of(maxmsg, msgsize);
    {
        let mut charges = ns.shared.mq_charges.lock();
        let c = charges.entry(creds.ruid).or_insert(0);
        match c.checked_add(charge) {
            Some(t) if t <= req.limit => *c = t,
            _ => {
                if *c == 0 {
                    charges.remove(&creds.ruid);
                }
                return Err(give_back(Errno::EMFILE));
            }
        }
    }
    let eventfd = host
        .eventfd(0, false)
        .ok()
        .map(|fd| HostFd::new(fd, Arc::clone(host)));
    let q = Arc::new(MqQueue {
        uid: creds.fsuid,
        gid: creds.fsgid,
        mode: (req.mode & !req.umask & 0o777) as u16,
        maxmsg,
        msgsize,
        charge,
        charged_uid: creds.ruid,
        shared: Arc::clone(&ns.shared),
        live,
        state: Lock::new(MqState::default()),
        eventfd,
    });
    dir.queues.insert(req.name.to_vec(), Arc::clone(&q));
    Ok(q)
}

/// `mq_unlink` after the name checks: a missing name `ENOENT`; the caller's filesystem uid must
/// be the queue's owner or the namespace's creator, or the caller holds `CAP_FOWNER` (`EPERM`).
pub fn unlink(ns: &IpcNamespace, creds: &Credentials, name: &[u8]) -> SysResult<()> {
    let mut dir = ns.mq.lock();
    let q = dir.queues.get(name).ok_or(Errno::ENOENT)?;
    if creds.fsuid != q.uid && creds.fsuid != ns.creator_uid() && !creds.has(CAP_FOWNER) {
        return Err(Errno::EPERM);
    }
    dir.queues.remove(name);
    Ok(())
}

fn may_access(creds: &Credentials, uid: u32, gid: u32, mode: u16, want: u16) -> bool {
    if creds.has(CAP_DAC_OVERRIDE) {
        return true;
    }
    // `CAP_DAC_READ_SEARCH` grants a read, as the kernel's check of a file grants it.
    if want & !4 == 0 && creds.has(CAP_DAC_READ_SEARCH) {
        return true;
    }
    let granted = if creds.fsuid == uid {
        mode >> 6
    } else if creds.fsgid == gid || creds.groups.binary_search(&gid).is_ok() {
        mode >> 3
    } else {
        mode
    };
    want & !granted & 7 == 0
}

// ---- The calls.

/// The open file object of a queue's descriptor.
#[derive(Debug)]
pub struct MqFile {
    pub queue: Arc<MqQueue>,
}

impl FileObject for MqFile {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A `read` of a queue's descriptor: its status line, as the kernel's file of the queue reads,
/// cut to the buffer; the notifying process's ID as the reader sees it.
pub fn read_status(
    ctx: &ThreadContext,
    file: &crate::fs::OpenFile,
    vectors: &crate::io::user::Vectors,
) -> SysResult<u64> {
    let q = file
        .object
        .as_ref()
        .and_then(|o| o.as_any().downcast_ref::<MqFile>())
        .ok_or(Errno::EBADF)?;
    let text = q.queue.status(|p| crate::proc::ids::local(ctx, p.id()));
    let n = text
        .len()
        .min(usize::try_from(vectors.total).unwrap_or(usize::MAX));
    vectors.scatter(ctx, 0, &text[..n]).map(|n| n as u64)
}

/// Reads a name of at most 4,096 bytes up to its NUL, never past a page it does not need.
fn read_name(ctx: &ThreadContext, addr: u64) -> SysResult<Vec<u8>> {
    let mut out = Vec::new();
    if ctx.space.copied_string(addr, &mut out) {
        return Ok(out);
    }
    let mut at = addr;
    loop {
        let to_page = 4096 - (at & 4095);
        let n = to_page.min(64) as usize;
        let chunk = read_mem(ctx, at, n)?;
        if let Some(end) = chunk.iter().position(|&b| b == 0) {
            out.extend_from_slice(&chunk[..end]);
            return Ok(out);
        }
        out.extend_from_slice(&chunk);
        if out.len() >= 4096 {
            return Err(Errno::ENAMETOOLONG);
        }
        at += n as u64;
    }
}

/// A real-time deadline, converted once to the monotonic clock: a fault `EFAULT`, negative
/// seconds or nanoseconds outside 0 to 999,999,999 `EINVAL`.
fn deadline_of(ctx: &ThreadContext, addr: u64) -> SysResult<Option<Deadline>> {
    if addr == 0 {
        return Ok(None);
    }
    let t = read_mem(ctx, addr, 16)?;
    let (sec, nsec) = (get_i64(&t, 0), get_i64(&t, 8));
    if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
        return Err(Errno::EINVAL);
    }
    let host = ctx.host();
    let real = host.clock_gettime(CLOCK_REALTIME).map_or(0, |(s, n)| {
        s.max(0) as u64 * 1_000_000_000 + n.max(0) as u64
    });
    let at = (sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(nsec as u64);
    Ok(Some(Deadline {
        at_ns: monotonic_ns(&**host).saturating_add(at.saturating_sub(real)),
        slack: false,
    }))
}

/// The queue of a descriptor: not a queue `EBADF`.
fn queue_file(ctx: &mut ThreadContext, fd: i32) -> SysResult<(Arc<OpenFile>, Arc<MqQueue>)> {
    let file = fds::file(ctx, fd)?;
    let q = file
        .object
        .as_ref()
        .and_then(|o| o.as_any().downcast_ref::<MqFile>())
        .map(|m| Arc::clone(&m.queue))
        .ok_or(Errno::EBADF)?;
    Ok((file, q))
}

/// Sends a queue's notice, after its lock is free.
fn tell(ctx: &ThreadContext, notice: Option<Notice>) {
    if let Some(n) = notice {
        let info = SigInfo {
            signo: n.signo,
            code: SI_MESGQ,
            pid: n.to.pidns().local_id(n.pid).unwrap_or(0),
            uid: n.uid,
            value: n.value,
            ..SigInfo::default()
        };
        let _ = signals::send_process(&ctx.kernel, &n.to, info, false);
    }
}

/// `mq_open`.
pub fn mq_open(ctx: &mut ThreadContext) -> SysResult<u64> {
    let name_ptr = ctx.arg(0);
    let oflag = ctx.arg_i32(1);
    let mode = ctx.arg_u32(2);
    let attr_ptr = ctx.arg(3);
    let attr = if attr_ptr == 0 {
        None
    } else {
        Some(Attr::parse(&read_mem(ctx, attr_ptr, ATTR_SIZE)?))
    };
    let name = read_name(ctx, name_ptr)?;
    if name.is_empty() {
        return Err(Errno::ENOENT);
    }
    // A full table makes no queue.
    if !fds::number_free(ctx) {
        return Err(Errno::EMFILE);
    }
    check_name(&name, Errno::EINVAL)?;
    let ns = namespace(ctx);
    let creds = ctx.thread.creds.get();
    let limit = ctx.process.state.lock().rlimits.get(RLIMIT_MSGQUEUE).soft;
    let umask = ctx.thread.fs.context.get().umask();
    let host = Arc::clone(ctx.host());
    let queue = open(
        &ns,
        &host,
        &creds,
        OpenRequest {
            name: &name,
            oflag,
            mode,
            umask,
            attr: attr.filter(|_| oflag & O_CREAT != 0),
            limit,
        },
    )?;
    let file = OpenFile::new(OpenFileInit {
        kind: FileKind::MessageQueue,
        status: (oflag & (O_ACCMODE | O_NONBLOCK)) as u32,
        real: None,
        path: None,
        mount: 0,
        id: FileId::default(),
        object: Some(Arc::new(MqFile { queue })),
    });
    let fd = fds::install(ctx, file, 0, true)?;
    Ok(fd as u64)
}

/// The names of the caller's IPC namespace's queues: an mqueue mount's directory.
pub fn tree_names(ctx: &ThreadContext) -> Vec<Vec<u8>> {
    namespace(ctx).mq.lock().names()
}

/// A queue of the caller's IPC namespace by its name in an mqueue mount.
pub fn tree_queue(ctx: &ThreadContext, name: &[u8]) -> Option<Arc<MqQueue>> {
    namespace(ctx).mq.lock().get(name)
}

/// An `open` of a queue's file in an mqueue mount: the queue as `mq_open` opens an existing one
/// (the access check `EACCES`), its file holding the mount's path.
pub fn open_in_tree(
    ctx: &mut ThreadContext,
    name: &[u8],
    flags: u32,
    path: Arc<[u8]>,
) -> SysResult<Arc<OpenFile>> {
    let ns = namespace(ctx);
    let creds = ctx.thread.creds.get();
    let host = Arc::clone(ctx.host());
    let oflag = (flags as i32) & (O_ACCMODE | O_NONBLOCK);
    let queue = open(
        &ns,
        &host,
        &creds,
        OpenRequest {
            name,
            oflag,
            mode: 0,
            umask: 0,
            attr: None,
            limit: 0,
        },
    )?;
    Ok(OpenFile::new(OpenFileInit {
        kind: FileKind::MessageQueue,
        status: (oflag & (O_ACCMODE | O_NONBLOCK)) as u32,
        real: None,
        path: Some(path),
        mount: 0,
        id: FileId::default(),
        object: Some(Arc::new(MqFile { queue })),
    }))
}

/// An `unlink` of a name in an mqueue mount: the queue's `mq_unlink`.
pub fn unlink_in_tree(ctx: &ThreadContext, name: &[u8]) -> SysResult<()> {
    let ns = namespace(ctx);
    let creds = ctx.thread.creds.get();
    unlink(&ns, &creds, name)
}

/// `mq_unlink`.
pub fn mq_unlink(ctx: &mut ThreadContext) -> SysResult<u64> {
    let name = read_name(ctx, ctx.arg(0))?;
    check_name(&name, Errno::ENOENT)?;
    let ns = namespace(ctx);
    let creds = ctx.thread.creds.get();
    unlink(&ns, &creds, &name).map(|()| 0)
}

/// `mq_timedsend`.
pub fn mq_timedsend(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let ptr = ctx.arg(1);
    let len = ctx.arg(2);
    let prio = ctx.arg_u32(3);
    let deadline = deadline_of(ctx, ctx.arg(4))?;
    if prio >= PRIO_MAX {
        return Err(Errno::EINVAL);
    }
    let (file, q) = queue_file(ctx, fd)?;
    if !file.writable() {
        return Err(Errno::EBADF);
    }
    if len > q.msgsize as u64 {
        return Err(Errno::EMSGSIZE);
    }
    let data = read_mem(ctx, ptr, len as usize)?;
    let nonblock = file.status() & O_NONBLOCK as u32 != 0;
    let host = Arc::clone(ctx.host());
    let sender = (ctx.process.id(), ctx.thread.creds.get().ruid);
    let notice = q.send(
        &ctx.thread,
        &host,
        sender,
        data,
        prio,
        Blocking { nonblock, deadline },
    )?;
    tell(ctx, notice);
    Ok(0)
}

/// `mq_timedreceive`.
pub fn mq_timedreceive(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let ptr = ctx.arg(1);
    let len = ctx.arg(2);
    let prio_ptr = ctx.arg(3);
    let deadline = deadline_of(ctx, ctx.arg(4))?;
    let (file, q) = queue_file(ctx, fd)?;
    if !file.readable() {
        return Err(Errno::EBADF);
    }
    let nonblock = file.status() & O_NONBLOCK as u32 != 0;
    let host = Arc::clone(ctx.host());
    let (data, prio) = q.receive(&ctx.thread, &host, len, Blocking { nonblock, deadline })?;
    write_mem(ctx, ptr, &data)?;
    if prio_ptr != 0 {
        write_mem(ctx, prio_ptr, &prio.to_le_bytes())?;
    }
    Ok(data.len() as u64)
}

/// `mq_notify`.
pub fn mq_notify(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let ptr = ctx.arg(1);
    let reg = if ptr == 0 {
        None
    } else {
        let ev = read_mem(ctx, ptr, SIGEVENT_SIZE)?;
        let value = get_i64(&ev, 0) as u64;
        let signo = i32::from_le_bytes([ev[8], ev[9], ev[10], ev[11]]);
        let kind = i32::from_le_bytes([ev[12], ev[13], ev[14], ev[15]]);
        match kind {
            SIGEV_SIGNAL if !(0..=64).contains(&signo) => return Err(Errno::EINVAL),
            SIGEV_SIGNAL | SIGEV_NONE => {}
            SIGEV_THREAD => return Err(Errno::EOPNOTSUPP),
            _ => return Err(Errno::EINVAL),
        }
        Some(Registration {
            owner: Arc::downgrade(&ctx.process),
            exec_count: ctx.process.exec_count(),
            kind,
            signo: signo as u32,
            value,
        })
    };
    let (_, q) = queue_file(ctx, fd)?;
    q.notify(&ctx.process, reg).map(|()| 0)
}

/// `mq_getsetattr`: new attributes with a flag other than `O_NONBLOCK` `EINVAL`, before the
/// descriptor.
pub fn mq_getsetattr(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let new_ptr = ctx.arg(1);
    let old_ptr = ctx.arg(2);
    let new = if new_ptr == 0 {
        None
    } else {
        let a = Attr::parse(&read_mem(ctx, new_ptr, ATTR_SIZE)?);
        if a.flags & !i64::from(O_NONBLOCK) != 0 {
            return Err(Errno::EINVAL);
        }
        Some(a)
    };
    let (file, q) = queue_file(ctx, fd)?;
    let status = file.status();
    if old_ptr != 0 {
        let old = q.attr(i64::from(status & O_NONBLOCK as u32));
        write_mem(ctx, old_ptr, &old.encode())?;
    }
    if let Some(a) = new {
        let s = status & !(O_NONBLOCK as u32) | (a.flags as u32 & O_NONBLOCK as u32);
        file.set_status(s);
    }
    Ok(0)
}

/// The end of a descriptor of a queue by `process` (a `close`, `dup2` or `dup3` over it,
/// `close_range`, close-on-exec, the end of its table): its registration ends.
pub fn descriptor_ended(process: &Process, file: &OpenFile) {
    if let Some(m) = file
        .object
        .as_ref()
        .and_then(|o| o.as_any().downcast_ref::<MqFile>())
    {
        m.queue.descriptor_ended(process);
    }
}

#[cfg(test)]
#[path = "mq.test.rs"]
mod tests;
