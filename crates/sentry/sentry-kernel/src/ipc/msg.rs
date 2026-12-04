//! System V message queues.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::ns::{
    GetRules, IPC_INFO, IPC_NOWAIT, IPC_RMID, IPC_SET, IPC_STAT, IpcNamespace, Obj, PERM_SIZE,
    Perm, READ, WRITE, get, put_i32, put_i64, put_u16, put_u64,
};
use super::{Waiters, namespace, now_secs, read_mem, reader_pid, write_mem};
use crate::context::ThreadContext;
use crate::platform::{Errno, SysResult};
use crate::task::cred::CAP_SYS_RESOURCE;
use crate::wait::{WaitEnd, Watch};

/// The longest message.
pub const MSGMAX: u64 = 8192;
/// A new queue's byte limit, and the limit `IPC_SET` may raise to without `CAP_SYS_RESOURCE`.
pub const MSGMNB: u64 = 16_384;
/// Queues of one namespace.
pub const MSGMNI: usize = 32_000;
/// The record each message costs in the sentry-wide room.
pub const RECORD: u64 = 48;
/// The room of the messages of all namespaces.
pub const ROOM: u64 = MSGMNI as u64 * MSGMNB;

pub const MSG_NOERROR: i32 = 0o10000;
pub const MSG_EXCEPT: i32 = 0o20000;
pub const MSG_COPY: i32 = 0o40000;

pub const MSG_STAT: i32 = 11;
pub const MSG_INFO: i32 = 12;
pub const MSG_STAT_ANY: i32 = 13;

/// The size of the queue's record.
pub const DS_SIZE: usize = 120;
/// The size of `struct msginfo`.
pub const INFO_SIZE: usize = 32;

/// One message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub mtype: i64,
    pub text: Vec<u8>,
}

/// A queue.
#[derive(Debug)]
pub struct MsgQueue {
    messages: VecDeque<Message>,
    bytes: u64,
    qbytes: u64,
    stime: i64,
    rtime: i64,
    ctime: i64,
    lspid: i32,
    lrpid: i32,
    waiters: Waiters,
}

impl MsgQueue {
    fn new(now: i64) -> MsgQueue {
        MsgQueue {
            messages: VecDeque::new(),
            bytes: 0,
            qbytes: MSGMNB,
            stime: 0,
            rtime: 0,
            ctime: now,
            lspid: 0,
            lrpid: 0,
            waiters: Waiters::default(),
        }
    }

    /// The sentry-wide room the queue's messages hold.
    pub fn room(&self) -> u64 {
        self.bytes + RECORD * self.messages.len() as u64
    }

    fn fits(&self, len: u64) -> bool {
        self.bytes + len <= self.qbytes && (self.messages.len() as u64) < self.qbytes
    }

    /// The position of the message a receive picks.
    fn pick(&self, mtype: i64, flags: i32) -> Option<usize> {
        if flags & MSG_COPY != 0 {
            return usize::try_from(mtype)
                .ok()
                .filter(|&i| i < self.messages.len());
        }
        if mtype == 0 {
            return (!self.messages.is_empty()).then_some(0);
        }
        if mtype > 0 {
            let except = flags & MSG_EXCEPT != 0;
            return self
                .messages
                .iter()
                .position(|m| (m.mtype == mtype) != except);
        }
        let bound = mtype.unsigned_abs();
        let mut best: Option<(usize, i64)> = None;
        for (i, m) in self.messages.iter().enumerate() {
            if m.mtype.unsigned_abs() <= bound
                && m.mtype > 0
                && best.is_none_or(|(_, t)| m.mtype < t)
            {
                best = Some((i, m.mtype));
            }
        }
        best.map(|(i, _)| i)
    }
}

/// The room a send took, given back unless it passed to a queue.
struct Room<'a> {
    ns: &'a IpcNamespace,
    amount: u64,
}

impl<'a> Room<'a> {
    fn take(ns: &'a IpcNamespace, amount: u64) -> SysResult<Room<'a>> {
        ns.shared
            .message_room
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |r| {
                r.checked_add(amount).filter(|&n| n <= ROOM)
            })
            .map_err(|_| Errno::ENOMEM)?;
        Ok(Room { ns, amount })
    }

    fn pass(mut self) {
        self.amount = 0;
    }
}

impl Drop for Room<'_> {
    fn drop(&mut self) {
        if self.amount != 0 {
            self.ns
                .shared
                .message_room
                .fetch_sub(self.amount, Ordering::AcqRel);
        }
    }
}

/// `msgget`.
pub fn msgget(ctx: &mut ThreadContext) -> SysResult<u64> {
    let key = ctx.arg_i32(0);
    let flags = ctx.arg_i32(1);
    let ns = namespace(ctx);
    let creds = ctx.thread.creds.get();
    let now = now_secs(ctx);
    let id = get(
        &ns.msg,
        &creds,
        GetRules {
            owner: &ns.owner(),
            key,
            flags,
            check: &|_| Ok(()),
        },
        |reg| {
            Ok(reg
                .insert(Perm::new(key, flags, &creds), MsgQueue::new(now))?
                .id)
        },
    )?;
    Ok(id as u64)
}

/// `msgsnd`.
pub fn msgsnd(ctx: &mut ThreadContext) -> SysResult<u64> {
    let id = ctx.arg_i32(0);
    let msgp = ctx.arg(1);
    let size = ctx.arg(2);
    let flags = ctx.arg_i32(3);
    let mtype = i64::from_le_bytes(read_mem(ctx, msgp, 8)?.try_into().unwrap_or([0; 8]));
    if size > MSGMAX || id < 0 {
        return Err(Errno::EINVAL);
    }
    if mtype < 1 {
        return Err(Errno::EINVAL);
    }
    let ns = namespace(ctx);
    let room = Room::take(&ns, size + RECORD)?;
    let text = read_mem(ctx, msgp.wrapping_add(8), size as usize)?;
    let obj = ns.msg.lock().by_id(id)?;
    let creds = ctx.thread.creds.get();
    let pid = ctx.process.id();
    let host = std::sync::Arc::clone(ctx.host());
    let mut message = Some(Message { mtype, text });
    let mut woken = Vec::new();
    let got = ctx.thread.block_until(&host, None, Watch::Park, |_| {
        let mut s = obj.state.lock();
        if !s.perm.allows(&creds, &ns.owner(), WRITE) {
            return Some(Err(Errno::EACCES));
        }
        if s.removed {
            return Some(Err(Errno::EIDRM));
        }
        let len = message.as_ref().map_or(0, |m| m.text.len() as u64);
        if s.inner.fits(len) {
            let q = &mut s.inner;
            if let Some(m) = message.take() {
                q.messages.push_back(m);
            }
            q.bytes += len;
            q.lspid = pid;
            q.stime = now_secs_of(&host);
            woken = q.waiters.take();
            return Some(Ok(0));
        }
        if flags & IPC_NOWAIT != 0 {
            return Some(Err(Errno::EAGAIN));
        }
        s.inner.waiters.add(&ctx.thread);
        None
    });
    obj.state.lock().inner.waiters.remove(&ctx.thread);
    super::wake(&*host, woken);
    match got {
        Ok(Ok(v)) => {
            room.pass();
            Ok(v)
        }
        Ok(Err(e)) => Err(e),
        Err(WaitEnd::Interrupted) => Err(Errno::ERESTARTNOHAND),
        Err(WaitEnd::Timeout) => Err(Errno::EAGAIN),
        Err(WaitEnd::Error(e)) => Err(e),
    }
}

fn now_secs_of(host: &Arc<dyn crate::platform::Host>) -> i64 {
    host.clock_gettime(crate::platform::CLOCK_REALTIME)
        .map_or(0, |(s, _)| s)
}

/// `msgrcv`.
pub fn msgrcv(ctx: &mut ThreadContext) -> SysResult<u64> {
    let id = ctx.arg_i32(0);
    let msgp = ctx.arg(1);
    let mut size = ctx.arg(2) as i64;
    let mtype = ctx.arg(3) as i64;
    let flags = ctx.arg_i32(4);
    if id < 0 || size < 0 {
        return Err(Errno::EINVAL);
    }
    if flags & MSG_COPY != 0 {
        if flags & IPC_NOWAIT == 0 || flags & MSG_EXCEPT != 0 {
            return Err(Errno::EINVAL);
        }
        size = size.min(MSGMAX as i64);
    }
    let size = size as u64;
    let ns = namespace(ctx);
    let obj = ns.msg.lock().by_id(id)?;
    let creds = ctx.thread.creds.get();
    let pid = ctx.process.id();
    let host = Arc::clone(ctx.host());
    let mut woken = Vec::new();
    let got = ctx.thread.block_until(&host, None, Watch::Park, |_| {
        let mut s = obj.state.lock();
        if !s.perm.allows(&creds, &ns.owner(), READ) {
            return Some(Err(Errno::EACCES));
        }
        if s.removed {
            return Some(Err(Errno::EIDRM));
        }
        if let Some(i) = s.inner.pick(mtype, flags) {
            let len = s.inner.messages[i].text.len() as u64;
            if size < len && flags & MSG_NOERROR == 0 {
                return Some(Err(Errno::E2BIG));
            }
            if flags & MSG_COPY != 0 {
                if size < len {
                    return Some(Err(Errno::EINVAL));
                }
                return Some(Ok(s.inner.messages[i].clone()));
            }
            let q = &mut s.inner;
            let m = q.messages.remove(i)?;
            q.bytes -= len;
            q.lrpid = pid;
            q.rtime = now_secs_of(&host);
            woken = q.waiters.take();
            ns.shared
                .message_room
                .fetch_sub(len + RECORD, Ordering::AcqRel);
            return Some(Ok(m));
        }
        if flags & IPC_NOWAIT != 0 {
            return Some(Err(Errno::ENOMSG));
        }
        s.inner.waiters.add(&ctx.thread);
        None
    });
    obj.state.lock().inner.waiters.remove(&ctx.thread);
    super::wake(&*host, woken);
    let message = match got {
        Ok(Ok(m)) => m,
        Ok(Err(e)) => return Err(e),
        Err(WaitEnd::Interrupted) => return Err(Errno::ERESTARTNOHAND),
        Err(WaitEnd::Timeout) => return Err(Errno::ENOMSG),
        Err(WaitEnd::Error(e)) => return Err(e),
    };
    let n = (message.text.len() as u64).min(size) as usize;
    write_mem(ctx, msgp, &message.mtype.to_le_bytes())?;
    write_mem(ctx, msgp.wrapping_add(8), &message.text[..n])?;
    Ok(n as u64)
}

/// `msgctl`.
pub fn msgctl(ctx: &mut ThreadContext) -> SysResult<u64> {
    let id = ctx.arg_i32(0);
    let cmd = ctx.arg_i32(1);
    let buf = ctx.arg(2);
    if id < 0 || cmd < 0 {
        return Err(Errno::EINVAL);
    }
    let ns = namespace(ctx);
    let creds = ctx.thread.creds.get();
    match cmd {
        IPC_INFO | MSG_INFO => {
            let (max, in_use) = {
                let reg = ns.msg.lock();
                (reg.max_index(), reg.in_use())
            };
            let mut info = [0u8; INFO_SIZE];
            if cmd == MSG_INFO {
                let (count, bytes) = ns_totals(&ns);
                put_i32(&mut info, 0, in_use as i32);
                put_i32(&mut info, 4, count as i32);
                put_i32(&mut info, 24, bytes as i32);
            } else {
                put_i32(&mut info, 0, (MSGMNI as u64 * MSGMNB / 1024) as i32);
                put_i32(&mut info, 4, MSGMNB as i32);
                put_i32(&mut info, 24, MSGMNB as i32);
            }
            put_i32(&mut info, 8, MSGMAX as i32);
            put_i32(&mut info, 12, MSGMNB as i32);
            put_i32(&mut info, 16, MSGMNI as i32);
            put_i32(&mut info, 20, 16);
            put_u16(&mut info, 28, 0xffff);
            write_mem(ctx, buf, &info)?;
            Ok(max as u64)
        }
        IPC_STAT | MSG_STAT | MSG_STAT_ANY => {
            let obj = if cmd == IPC_STAT {
                ns.msg.lock().by_id(id)?
            } else {
                ns.msg.lock().by_index(id)?
            };
            let record = {
                let s = obj.state.lock();
                if cmd != MSG_STAT_ANY && !s.perm.allows(&creds, &ns.owner(), READ) {
                    return Err(Errno::EACCES);
                }
                encode(ctx, &s.perm, &s.inner)
            };
            write_mem(ctx, buf, &record)?;
            Ok(if cmd == IPC_STAT { 0 } else { obj.id as u64 })
        }
        IPC_SET => {
            let record = read_mem(ctx, buf, DS_SIZE)?;
            let obj = ns.msg.lock().by_id(id)?;
            let woken = {
                let mut s = obj.state.lock();
                if !s.perm.may_change(&creds, &ns.owner()) {
                    return Err(Errno::EPERM);
                }
                let qbytes = super::ns::get_u64(&record, 88);
                if qbytes > MSGMNB && !creds.has(CAP_SYS_RESOURCE) {
                    return Err(Errno::EPERM);
                }
                s.perm.set_from(&record, &creds.userns)?;
                s.inner.qbytes = qbytes;
                s.inner.ctime = now_secs(ctx);
                s.inner.waiters.take()
            };
            super::wake(&**ctx.host(), woken);
            Ok(0)
        }
        IPC_RMID => {
            let obj = ns.msg.lock().by_id(id)?;
            let woken = remove(&ns, &obj, &creds)?;
            super::wake(&**ctx.host(), woken);
            Ok(0)
        }
        _ => Err(Errno::EINVAL),
    }
}

/// `IPC_RMID`: the owner check, then the queue goes, its room comes back and every waiter wakes.
fn remove(
    ns: &IpcNamespace,
    obj: &Arc<Obj<MsgQueue>>,
    creds: &crate::task::Credentials,
) -> SysResult<Vec<Arc<crate::task::Thread>>> {
    let mut reg = ns.msg.lock();
    let mut s = obj.state.lock();
    if !s.perm.may_change(creds, &ns.owner()) {
        return Err(Errno::EPERM);
    }
    s.removed = true;
    let room = s.inner.room();
    s.inner.messages.clear();
    s.inner.bytes = 0;
    ns.shared.message_room.fetch_sub(room, Ordering::AcqRel);
    let woken = s.inner.waiters.take();
    drop(s);
    reg.remove(obj);
    Ok(woken)
}

fn ns_totals(ns: &IpcNamespace) -> (u64, u64) {
    let reg = ns.msg.lock();
    let mut count = 0;
    let mut bytes = 0;
    for q in reg.all() {
        let s = q.state.lock();
        count += s.inner.messages.len() as u64;
        bytes += s.inner.bytes;
    }
    (count, bytes)
}

fn encode(ctx: &ThreadContext, perm: &Perm, q: &MsgQueue) -> [u8; DS_SIZE] {
    let mut out = [0u8; DS_SIZE];
    perm.encode(&mut out[..PERM_SIZE], &ctx.thread.creds.get().userns);
    put_i64(&mut out, 48, q.stime);
    put_i64(&mut out, 56, q.rtime);
    put_i64(&mut out, 64, q.ctime);
    put_u64(&mut out, 72, q.bytes);
    put_u64(&mut out, 80, q.messages.len() as u64);
    put_u64(&mut out, 88, q.qbytes);
    put_i32(&mut out, 96, reader_pid(ctx, q.lspid));
    put_i32(&mut out, 100, reader_pid(ctx, q.lrpid));
    out
}

#[cfg(test)]
#[path = "msg.test.rs"]
mod tests;
