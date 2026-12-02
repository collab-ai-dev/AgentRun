//! The `ptrace` call: the checks, attach, seize and `TRACEME`, the resumes, and the reads and
//! writes of a stopped tracee's registers, memory and state.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use agentrun_aspace_sys::abi::USER_TOP;

use super::stop::{attach_stop, set_work_bits};
use super::*;
use crate::context::ThreadContext;
use crate::platform::{Errno, Regs, SysResult};
use crate::signals::{
    SIGINFO_SIZE, SIGKILL, SigInfo, UNBLOCKABLE, read_bytes, send_thread, write_out,
};
use crate::task::cred::CAP_SYS_PTRACE;
use crate::task::pending::SIGMAX;
use crate::task::thread::{
    END_ELSEWHERE, WORK_PTRACE_INTERRUPT, WORK_SYSCALL_STOPS, WORK_SYSEMU, WORK_TRACE_MASK,
    WORK_TRACED,
};

/// The bytes of `struct user_regs_struct`.
pub const USER_REGS_SIZE: usize = 216;
/// The end of `struct user`: offsets at or past it answer `EIO`.
pub const USER_SIZE: u64 = 912;
/// The debug registers in `struct user`.
const DEBUG_REGS: std::ops::Range<u64> = 848..912;
/// The FPU registers a tracer reads with `GETFPREGS`.
const FPREGS_SIZE: usize = 512;
const NT_PRSTATUS: u32 = 1;
const NT_PRFPREG: u32 = 2;
const NT_X86_XSTATE: u32 = 0x202;
/// The flags a tracer may change.
const EFLAGS_USER: u64 = 0x50dd5;
const USER_CS: u64 = 0x33;
const USER_SS: u64 = 0x2b;
const ARCH_SET_GS: u64 = 0x1001;
const ARCH_SET_FS: u64 = 0x1002;
const ARCH_GET_FS: u64 = 0x1003;
const ARCH_GET_GS: u64 = 0x1004;

/// The 27 words of `struct user_regs_struct` from a stop's registers.
pub fn user_regs(r: &Regs, orig_rax: u64) -> [u64; 27] {
    [
        r.r15, r.r14, r.r13, r.r12, r.rbp, r.rbx, r.r11, r.r10, r.r9, r.r8, r.rax, r.rcx, r.rdx,
        r.rsi, r.rdi, orig_rax, r.rip, USER_CS, r.rflags, r.rsp, USER_SS, r.fsbase, r.gsbase, 0, 0,
        0, 0,
    ]
}

/// Sets word `i` of `struct user_regs_struct`, with the checks of `SETREGS`.
fn set_user_reg(r: &mut Regs, orig_rax: &mut u64, i: usize, v: u64) -> SysResult<()> {
    match i {
        0 => r.r15 = v,
        1 => r.r14 = v,
        2 => r.r13 = v,
        3 => r.r12 = v,
        4 => r.rbp = v,
        5 => r.rbx = v,
        6 => r.r11 = v,
        7 => r.r10 = v,
        8 => r.r9 = v,
        9 => r.r8 = v,
        10 => r.rax = v,
        11 => r.rcx = v,
        12 => r.rdx = v,
        13 => r.rsi = v,
        14 => r.rdi = v,
        15 => *orig_rax = v,
        16 => r.rip = v,
        17 if v == USER_CS => {}
        18 => r.rflags = (r.rflags & !EFLAGS_USER) | (v & EFLAGS_USER),
        19 => r.rsp = v,
        20 if v == USER_SS => {}
        21 if v < USER_TOP => r.fsbase = v,
        22 if v < USER_TOP => r.gsbase = v,
        23..=26 if v == 0 => {}
        _ => return Err(Errno::EIO),
    }
    Ok(())
}

/// Sets the words of a register set, in order; a bad word answers `EIO` and changes nothing.
fn set_user_regs(r: &mut Regs, orig_rax: &mut u64, words: &[u64]) -> SysResult<()> {
    let (mut regs, mut orig) = (*r, *orig_rax);
    for (i, w) in words.iter().enumerate() {
        set_user_reg(&mut regs, &mut orig, i, *w)?;
    }
    *r = regs;
    *orig_rax = orig;
    Ok(())
}

fn words_of(b: &[u8]) -> Vec<u64> {
    b.chunks_exact(8)
        .map(|c| {
            let mut w = [0u8; 8];
            w.copy_from_slice(c);
            u64::from_ne_bytes(w)
        })
        .collect()
}

fn bytes_of(words: &[u64]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_ne_bytes()).collect()
}

/// The tracee of a request, with its trace: it must exist, be traced by the calling thread and
/// not have ended (`ESRCH`).
fn tracee(ctx: &ThreadContext, tid: i32) -> SysResult<(Arc<Thread>, Arc<Trace>)> {
    let global = ctx.process.pidns().global_id(tid).ok_or(Errno::ESRCH)?;
    let t = ctx.kernel.table.lock().thread(global).cloned();
    let t = t.ok_or(Errno::ESRCH)?;
    let trace = t.ptrace.get().ok_or(Errno::ESRCH)?;
    if !trace.traced_by(&ctx.thread) || !t.alive() {
        return Err(Errno::ESRCH);
    }
    Ok((t, trace))
}

/// Runs `f` on the tracee's stop, which must have no resume yet (`ESRCH`).
fn with_stop<T>(trace: &Trace, f: impl FnOnce(&mut StopState) -> SysResult<T>) -> SysResult<T> {
    let mut st = trace.state.lock();
    if st.resume.is_some() {
        return Err(Errno::ESRCH);
    }
    let stop = st.stop.as_mut().ok_or(Errno::ESRCH)?;
    f(stop)
}

/// Gives the tracee its resume and wakes it.
fn resume(ctx: &ThreadContext, thread: &Thread, trace: &Trace, r: Resume) -> SysResult<u64> {
    {
        let mut st = trace.state.lock();
        if st.stop.is_none() || st.resume.is_some() {
            return Err(Errno::ESRCH);
        }
        st.resume = Some(r);
        if let Resume::Detach { .. } = r {
            st.ended = true;
        }
    }
    thread.wake(&**ctx.kernel.host());
    Ok(0)
}

/// `ptrace(request, pid, addr, data)`.
pub(crate) fn ptrace(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (request, pid, addr, data) = (ctx.arg(0), ctx.arg_i32(1), ctx.arg(2), ctx.arg(3));
    match request {
        PTRACE_TRACEME => traceme(ctx),
        PTRACE_ATTACH | PTRACE_SEIZE => attach(ctx, pid, request == PTRACE_SEIZE, addr, data),
        _ => {
            let (thread, trace) = tracee(ctx, pid)?;
            if request != PTRACE_KILL && request != PTRACE_INTERRUPT {
                with_stop(&trace, |_| Ok(()))?;
            }
            serve(ctx, request, &thread, &trace, addr, data)
        }
    }
}

fn serve(
    ctx: &mut ThreadContext,
    request: u64,
    thread: &Arc<Thread>,
    trace: &Arc<Trace>,
    addr: u64,
    data: u64,
) -> SysResult<u64> {
    match request {
        PTRACE_PEEKTEXT | PTRACE_PEEKDATA => {
            let space = tracee_space(thread, trace)?;
            let mut b = [0u8; 8];
            space.read(addr, &mut b).map_err(|_| Errno::EIO)?;
            write_out(ctx, data, &b)?;
            Ok(0)
        }
        PTRACE_POKETEXT | PTRACE_POKEDATA => {
            let space = tracee_space(thread, trace)?;
            space
                .write(addr, &data.to_ne_bytes())
                .map_err(|_| Errno::EIO)?;
            Ok(0)
        }
        PTRACE_PEEKUSR => {
            if addr & 7 != 0 || addr >= USER_SIZE {
                return Err(Errno::EIO);
            }
            let word = with_stop(trace, |s| {
                Ok(if (addr as usize) < USER_REGS_SIZE {
                    user_regs(&s.regs, s.orig_rax)[addr as usize / 8]
                } else {
                    0
                })
            })?;
            write_out(ctx, data, &word.to_ne_bytes())?;
            Ok(0)
        }
        PTRACE_POKEUSR => {
            if addr & 7 != 0 || addr >= USER_SIZE {
                return Err(Errno::EIO);
            }
            if (addr as usize) < USER_REGS_SIZE {
                return with_stop(trace, |s| {
                    let (mut r, mut o) = (s.regs, s.orig_rax);
                    set_user_reg(&mut r, &mut o, addr as usize / 8, data)?;
                    s.regs = r;
                    s.orig_rax = o;
                    s.regs_changed = true;
                    Ok(0)
                });
            }
            if DEBUG_REGS.contains(&addr) && addr != 880 && addr != 888 && data == 0 {
                return Ok(0);
            }
            Err(Errno::EIO)
        }
        PTRACE_GETREGS => {
            let words = with_stop(trace, |s| Ok(user_regs(&s.regs, s.orig_rax)))?;
            write_out(ctx, data, &bytes_of(&words))?;
            Ok(0)
        }
        PTRACE_SETREGS => {
            let mut b = [0u8; USER_REGS_SIZE];
            read_bytes(ctx, data, &mut b)?;
            let words = words_of(&b);
            with_stop(trace, |s| {
                set_user_regs(&mut s.regs, &mut s.orig_rax, &words)?;
                s.regs_changed = true;
                Ok(0)
            })
        }
        PTRACE_GETFPREGS => {
            let mut b = with_stop(trace, |s| Ok(s.fpu.clone()))?;
            b.resize(FPREGS_SIZE, 0);
            write_out(ctx, data, &b[..FPREGS_SIZE])?;
            Ok(0)
        }
        PTRACE_SETFPREGS => {
            let mut b = [0u8; FPREGS_SIZE];
            read_bytes(ctx, data, &mut b)?;
            with_stop(trace, |s| set_fpregs(s, &b))
        }
        PTRACE_GETREGSET | PTRACE_SETREGSET => regset(ctx, trace, request, addr, data),
        PTRACE_CONT | PTRACE_SYSCALL | PTRACE_SYSEMU => {
            if data > u64::from(SIGMAX) {
                return Err(Errno::EIO);
            }
            let (set, clear) = match request {
                PTRACE_SYSCALL => (WORK_SYSCALL_STOPS, WORK_SYSEMU),
                PTRACE_SYSEMU => (WORK_SYSEMU, WORK_SYSCALL_STOPS),
                _ => (0, WORK_SYSCALL_STOPS | WORK_SYSEMU),
            };
            set_work_bits(thread, set, clear);
            resume(ctx, thread, trace, Resume::Run { signo: data as u32 })
        }
        PTRACE_SINGLESTEP | PTRACE_SYSEMU_SINGLESTEP => Err(Errno::EIO),
        PTRACE_KILL => {
            let process = thread.process().ok_or(Errno::ESRCH)?;
            let _ = send_thread(
                &ctx.kernel,
                &process,
                thread,
                SigInfo::kernel(SIGKILL),
                false,
            );
            Ok(0)
        }
        PTRACE_DETACH => {
            if data > u64::from(SIGMAX) {
                return Err(Errno::EIO);
            }
            ctx.process
                .ptrace
                .tracees
                .lock()
                .retain(|t| !Arc::ptr_eq(t, thread));
            set_work_bits(thread, 0, WORK_TRACE_MASK);
            let r = resume(ctx, thread, trace, Resume::Detach { signo: data as u32 });
            *thread.ptrace.trace.lock() = None;
            r
        }
        PTRACE_INTERRUPT => {
            if !trace.seized {
                return Err(Errno::EIO);
            }
            set_work_bits(thread, WORK_PTRACE_INTERRUPT, 0);
            thread.interrupt(&**ctx.kernel.host(), ctx.kernel.log());
            Ok(0)
        }
        PTRACE_LISTEN => {
            let listens = with_stop(trace, |s| {
                Ok(trace.seized
                    && s.kind == StopKind::Group
                    && (s.code >> 8) == PTRACE_EVENT_STOP as i32)
            })?;
            if !listens {
                return Err(Errno::EIO);
            }
            resume(ctx, thread, trace, Resume::Listen)
        }
        PTRACE_SETOPTIONS => {
            if data > u64::from(u32::MAX) || data as u32 & !PTRACE_O_MASK != 0 {
                return Err(Errno::EINVAL);
            }
            trace.state.lock().options = data as u32;
            Ok(0)
        }
        PTRACE_GETEVENTMSG => {
            let msg = trace.state.lock().event_msg;
            write_out(ctx, data, &msg.to_ne_bytes())?;
            Ok(0)
        }
        PTRACE_GETSIGINFO => {
            let info = with_stop(trace, |s| s.info.ok_or(Errno::EINVAL))?;
            write_out(ctx, data, &info.to_bytes())?;
            Ok(0)
        }
        PTRACE_SETSIGINFO => {
            let mut b = [0u8; SIGINFO_SIZE];
            read_bytes(ctx, data, &mut b)?;
            let info = SigInfo::from_tracer(&b);
            with_stop(trace, |s| {
                if s.info.is_none() {
                    return Err(Errno::EINVAL);
                }
                s.info = Some(info);
                Ok(0)
            })
        }
        PTRACE_GETSIGMASK | PTRACE_SETSIGMASK => {
            if addr != 8 {
                return Err(Errno::EINVAL);
            }
            if request == PTRACE_GETSIGMASK {
                let mask = thread.signals.blocked.load(Ordering::SeqCst);
                write_out(ctx, data, &mask.to_ne_bytes())?;
            } else {
                let mut b = [0u8; 8];
                read_bytes(ctx, data, &mut b)?;
                let mask = u64::from_ne_bytes(b) & !UNBLOCKABLE;
                thread.signals.blocked.store(mask, Ordering::SeqCst);
            }
            Ok(0)
        }
        PTRACE_GET_SYSCALL_INFO => syscall_info(ctx, trace, addr, data),
        PTRACE_ARCH_PRCTL => arch_prctl(ctx, trace, addr, data),
        _ => Err(Errno::EIO),
    }
}

/// The tracee's address space; an undumpable target needs the tracer's recorded credentials to
/// hold `CAP_SYS_PTRACE` over its memory's user namespace as it is now (`EIO`).
fn tracee_space(thread: &Thread, trace: &Trace) -> SysResult<Arc<dyn crate::platform::Space>> {
    let process = thread.process().ok_or(Errno::EIO)?;
    {
        let s = process.state.lock();
        if !s.dumpable && !trace.creds.capable_over(&s.mm_userns, CAP_SYS_PTRACE) {
            return Err(Errno::EIO);
        }
    }
    thread.space().ok_or(Errno::EIO)
}

/// A tracer's FPU registers: the MXCSR within the CPU's mask, then x87 and SSE marked in use.
fn set_fpregs(s: &mut StopState, b: &[u8; FPREGS_SIZE]) -> SysResult<u64> {
    if s.fpu.len() < FPREGS_SIZE {
        return Err(Errno::EIO);
    }
    let mxcsr = u32::from_ne_bytes([b[24], b[25], b[26], b[27]]);
    let mut mask = u32::from_ne_bytes([s.fpu[28], s.fpu[29], s.fpu[30], s.fpu[31]]);
    if mask == 0 {
        mask = 0xffbf;
    }
    if mxcsr & !mask != 0 {
        return Err(Errno::EINVAL);
    }
    s.fpu[..FPREGS_SIZE].copy_from_slice(b);
    if s.fpu.len() >= 520 {
        s.fpu[512] |= 3;
    }
    s.fpu_changed = true;
    Ok(0)
}

/// `GETREGSET` and `SETREGSET`: the `iovec` at `data`, the type in the low 32 bits of `addr`.
fn regset(
    ctx: &mut ThreadContext,
    trace: &Trace,
    request: u64,
    addr: u64,
    data: u64,
) -> SysResult<u64> {
    let mut iov = [0u8; 16];
    read_bytes(ctx, data, &mut iov)?;
    let base = u64::from_ne_bytes([
        iov[0], iov[1], iov[2], iov[3], iov[4], iov[5], iov[6], iov[7],
    ]);
    let len = u64::from_ne_bytes([
        iov[8], iov[9], iov[10], iov[11], iov[12], iov[13], iov[14], iov[15],
    ]) as usize;
    let kind = addr as u32;
    let image: Vec<u8> = with_stop(trace, |s| {
        Ok(match kind {
            NT_PRSTATUS => bytes_of(&user_regs(&s.regs, s.orig_rax)),
            NT_PRFPREG => {
                let mut f = s.fpu.clone();
                f.resize(FPREGS_SIZE, 0);
                f
            }
            NT_X86_XSTATE => s.fpu.clone(),
            _ => return Err(Errno::EINVAL),
        })
    })?;
    if !len.is_multiple_of(8) || len == 0 || image.is_empty() {
        return Err(Errno::EINVAL);
    }
    let moved = len.min(image.len());
    if request == PTRACE_GETREGSET {
        write_out(ctx, base, &image[..moved])?;
    } else {
        let mut b = vec![0u8; moved];
        read_bytes(ctx, base, &mut b)?;
        match kind {
            NT_PRSTATUS => {
                let words = words_of(&b);
                with_stop(trace, |s| {
                    set_user_regs(&mut s.regs, &mut s.orig_rax, &words)?;
                    s.regs_changed = true;
                    Ok(())
                })?;
            }
            NT_PRFPREG => {
                if len != FPREGS_SIZE {
                    return Err(Errno::EINVAL);
                }
                let mut f = [0u8; FPREGS_SIZE];
                f.copy_from_slice(&b);
                with_stop(trace, |s| set_fpregs(s, &f))?;
            }
            _ => {
                if len != image.len() {
                    return Err(Errno::EFAULT);
                }
                check_xstate(&b, ctx.kernel.host().xfeatures())?;
                with_stop(trace, |s| {
                    s.fpu.copy_from_slice(&b);
                    s.fpu_changed = true;
                    Ok(())
                })?;
            }
        }
    }
    let mut out = [0u8; 16];
    out[0..8].copy_from_slice(&base.to_ne_bytes());
    out[8..16].copy_from_slice(&(moved as u64).to_ne_bytes());
    write_out(ctx, data, &out)?;
    Ok(0)
}

/// The XSAVE header of a tracer's image: no feature outside the host's, 0 in its second word and
/// its last 48 bytes, a valid MXCSR when it names SSE or AVX state.
fn check_xstate(image: &[u8], host_features: u64) -> SysResult<()> {
    if image.len() < 576 {
        return Err(Errno::EINVAL);
    }
    let words = words_of(&image[512..576]);
    if words[0] & !host_features != 0 || words[1] != 0 || words[2..].iter().any(|w| *w != 0) {
        return Err(Errno::EINVAL);
    }
    if words[0] & 6 != 0 {
        let mxcsr = u32::from_ne_bytes([image[24], image[25], image[26], image[27]]);
        if mxcsr & !0xffff != 0 {
            return Err(Errno::EINVAL);
        }
    }
    Ok(())
}

/// `PTRACE_GET_SYSCALL_INFO`: copies the smaller size and answers the full one.
fn syscall_info(ctx: &mut ThreadContext, trace: &Trace, size: u64, data: u64) -> SysResult<u64> {
    let mut b = [0u8; 88];
    let msg = trace.state.lock().event_msg as u32;
    let full = with_stop(trace, |s| {
        b[4..8].copy_from_slice(&crate::signals::AUDIT_ARCH_X86_64.to_ne_bytes());
        b[8..16].copy_from_slice(&s.regs.rip.to_ne_bytes());
        b[16..24].copy_from_slice(&s.regs.rsp.to_ne_bytes());
        Ok(match s.kind {
            StopKind::SyscallEntry => {
                b[0] = 1;
                b[24..32].copy_from_slice(&s.orig_rax.to_ne_bytes());
                for (i, a) in s.regs.args().iter().enumerate() {
                    b[32 + i * 8..40 + i * 8].copy_from_slice(&a.to_ne_bytes());
                }
                80
            }
            StopKind::SyscallExit => {
                b[0] = 2;
                let rval = s.regs.rax as i64;
                b[24..32].copy_from_slice(&rval.to_ne_bytes());
                b[32] = u8::from(Errno::from_ret(rval).is_some());
                33
            }
            StopKind::Event(PTRACE_EVENT_SECCOMP) => {
                b[0] = 3;
                b[24..32].copy_from_slice(&s.orig_rax.to_ne_bytes());
                for (i, a) in s.regs.args().iter().enumerate() {
                    b[32 + i * 8..40 + i * 8].copy_from_slice(&a.to_ne_bytes());
                }
                b[80..84].copy_from_slice(&msg.to_ne_bytes());
                84
            }
            _ => 24,
        })
    })?;
    let n = (size as usize).min(full);
    if n > 0 {
        write_out(ctx, data, &b[..n])?;
    }
    Ok(full as u64)
}

/// `PTRACE_ARCH_PRCTL`: the code is in `data`.
fn arch_prctl(ctx: &mut ThreadContext, trace: &Trace, addr: u64, data: u64) -> SysResult<u64> {
    match data {
        ARCH_GET_FS | ARCH_GET_GS => {
            let v = with_stop(trace, |s| {
                Ok(if data == ARCH_GET_FS {
                    s.regs.fsbase
                } else {
                    s.regs.gsbase
                })
            })?;
            write_out(ctx, addr, &v.to_ne_bytes())?;
            Ok(0)
        }
        ARCH_SET_FS | ARCH_SET_GS => {
            if addr >= USER_TOP {
                return Err(Errno::EPERM);
            }
            with_stop(trace, |s| {
                if data == ARCH_SET_FS {
                    s.regs.fsbase = addr;
                } else {
                    s.regs.gsbase = addr;
                }
                s.regs_changed = true;
                Ok(0)
            })
        }
        _ => Err(Errno::EINVAL),
    }
}

/// `PTRACE_TRACEME`: the tracer is the parent's creator thread, else its first thread.
fn traceme(ctx: &mut ThreadContext) -> SysResult<u64> {
    if ctx.thread.ptrace.get().is_some() {
        return Err(Errno::EPERM);
    }
    let (parent, creator) = {
        let s = ctx.process.state.lock();
        (s.parent.upgrade(), s.creator_tid)
    };
    let parent = parent.ok_or(Errno::EPERM)?;
    if Arc::ptr_eq(&parent, ctx.kernel.init()) {
        return Err(Errno::EPERM);
    }
    let threads = {
        let s = parent.state.lock();
        if s.zombie.is_some() || s.exiting.is_some() {
            return Err(Errno::EPERM);
        }
        s.threads.clone()
    };
    let tracer = threads
        .iter()
        .find(|t| t.id() == creator)
        .or_else(|| threads.first())
        .cloned()
        .ok_or(Errno::EPERM)?;
    let tracer_creds = tracer.creds.get();
    let mine = ctx.thread.creds.get();
    if !tracer_creds.has(CAP_SYS_PTRACE) && mine.caps.permitted & !tracer_creds.caps.permitted != 0
    {
        return Err(Errno::EPERM);
    }
    let linked = {
        let mut list = parent.ptrace.tracees.lock();
        let linked = !tracer.ptrace.released();
        if linked {
            let t = Trace::new(&tracer, &parent, false, 0, tracer_creds);
            *ctx.thread.ptrace.trace.lock() = Some(t);
            list.push(Arc::clone(&ctx.thread));
        }
        linked
    };
    if linked {
        set_work_bits(&ctx.thread, WORK_TRACED, 0);
    }
    Ok(0)
}

/// `PTRACE_ATTACH` and `PTRACE_SEIZE`.
fn attach(ctx: &mut ThreadContext, tid: i32, seize: bool, addr: u64, data: u64) -> SysResult<u64> {
    if seize && (addr != 0 || data > u64::from(u32::MAX) || data as u32 & !PTRACE_O_MASK != 0) {
        return Err(Errno::EIO);
    }
    let options = if seize { data as u32 } else { 0 };
    let global = ctx.process.pidns().global_id(tid).ok_or(Errno::ESRCH)?;
    let target = ctx.kernel.table.lock().thread(global).cloned();
    let target = target.ok_or(Errno::ESRCH)?;
    let process = target.process().ok_or(Errno::ESRCH)?;
    if Arc::ptr_eq(&process, &ctx.process) {
        return Err(Errno::EPERM);
    }
    let mine = ctx.thread.creds.get();
    {
        let _guard = process.cred_guard.lock();
        {
            let s = process.state.lock();
            if s.zombie.is_some() || s.exiting.is_some() {
                return Err(Errno::EPERM);
            }
        }
        if !may_access(&mine, &ctx.process, &target.creds.get(), &process) {
            return Err(Errno::EPERM);
        }
        let mut slot = target.ptrace.trace.lock();
        if slot.is_some() {
            return Err(Errno::EPERM);
        }
        *slot = Some(Trace::new(
            &ctx.thread,
            &ctx.process,
            seize,
            options,
            Arc::clone(&mine),
        ));
    }
    set_work_bits(&target, WORK_TRACED, 0);
    std::sync::atomic::fence(Ordering::SeqCst);
    if target.end_word() == END_ELSEWHERE {
        *target.ptrace.trace.lock() = None;
        set_work_bits(&target, 0, WORK_TRACE_MASK);
        return Err(Errno::EPERM);
    }
    target.kick(ctx.kernel.log());
    ctx.process.ptrace.tracees.lock().push(Arc::clone(&target));
    if !seize {
        let _ = target.signals.pending.push(attach_stop(), u64::MAX, false);
    }
    target.interrupt(&**ctx.kernel.host(), ctx.kernel.log());
    Ok(0)
}
