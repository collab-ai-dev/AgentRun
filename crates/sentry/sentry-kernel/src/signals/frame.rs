//! The x86_64 signal frame: its build, `rt_sigreturn`, the alternate stack and `sigaltstack`, and
//! the FPU part through the platform.

use std::sync::atomic::Ordering;

use agentrun_aspace_sys::abi::loaded_rflags;

use super::{SA_NODEFER, SA_ONSTACK, SA_RESTORER, SIGSEGV, SigAction, SigInfo, UNBLOCKABLE};
use super::{read_bytes, write_out};
use crate::context::ThreadContext;
use crate::platform::{Errno, FrameFpu, Regs, SysResult};
use crate::proc;
use crate::task::ExitStatus;
use crate::task::pending::bit;
use crate::task::thread::WORK_TRACE_MASK;

pub const SS_ONSTACK: i32 = 1;
pub const SS_DISABLE: i32 = 2;
pub const SS_AUTODISARM: i32 = 1 << 31;
/// The least size `sigaltstack` takes.
pub const MINSIGSTKSZ: u64 = 2048;

/// The fixed part of a frame: the return address, the user context, the siginfo.
pub const FRAME_FIXED: u64 = 440;
/// The user context `rt_sigreturn` reads at the stack pointer.
pub const UCONTEXT_SIZE: usize = 304;
/// The red zone below the stack pointer.
const RED_ZONE: u64 = 128;
/// The magic of the software area of the FPU image, and the one after the image.
const FP_XSTATE_MAGIC1: u32 = 0x4650_5853;
const FP_XSTATE_MAGIC2: u32 = 0x4650_5845;
/// Where the software area lies in the image.
const SW_AREA: usize = 464;
/// `uc_flags`: `UC_FP_XSTATE | UC_SIGCONTEXT_SS | UC_STRICT_RESTORE_SS`.
const UC_FLAGS: u64 = 7;
/// `cs`, `gs`, `fs`, `ss` as the frame holds them.
const SEGMENTS: u64 = 0x33 | 0x2b << 48;
/// `TF`, `DF` and `RF`, cleared for a handler.
const HANDLER_CLEARS: u64 = 0x10500;

/// The alternate stack: `(base, flags, size)`, `(0, SS_DISABLE, 0)` at first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AltStack {
    pub sp: u64,
    pub flags: i32,
    pub size: u64,
}

impl Default for AltStack {
    fn default() -> AltStack {
        AltStack {
            sp: 0,
            flags: SS_DISABLE,
            size: 0,
        }
    }
}

impl AltStack {
    /// Whether no handler can enter it.
    pub fn disabled(&self) -> bool {
        self.size == 0 || (self.flags & !SS_AUTODISARM) == SS_DISABLE
    }

    /// The `stack_t` of the kernel: `ss_sp`, `ss_flags`, `ss_size`.
    pub fn to_bytes(&self, flags: i32) -> [u8; 24] {
        let mut b = [0u8; 24];
        b[0..8].copy_from_slice(&self.sp.to_ne_bytes());
        b[8..12].copy_from_slice(&flags.to_ne_bytes());
        b[16..24].copy_from_slice(&self.size.to_ne_bytes());
        b
    }

    pub fn from_bytes(b: &[u8]) -> AltStack {
        let mut sp = [0u8; 8];
        sp.copy_from_slice(&b[0..8]);
        let mut fl = [0u8; 4];
        fl.copy_from_slice(&b[8..12]);
        let mut size = [0u8; 8];
        size.copy_from_slice(&b[16..24]);
        AltStack {
            sp: u64::from_ne_bytes(sp),
            flags: i32::from_ne_bytes(fl),
            size: u64::from_ne_bytes(size),
        }
    }

    /// The flags a read of the stack answers at `rsp`: `SS_DISABLE` for size 0, `SS_ONSTACK`
    /// when the thread is on it, else 0, with the stored `SS_AUTODISARM`.
    pub fn read_flags(&self, rsp: u64) -> i32 {
        let mode = if self.size == 0 {
            SS_DISABLE
        } else if on_stack(self, rsp) {
            SS_ONSTACK
        } else {
            0
        };
        mode | (self.flags & SS_AUTODISARM)
    }
}

/// Whether `rsp` is on the alternate stack: never with `SS_AUTODISARM`; else
/// `ss_sp < rsp && rsp - ss_sp <= ss_size`, with no sum that a huge size overflows.
pub fn on_stack(stack: &AltStack, rsp: u64) -> bool {
    stack.flags & SS_AUTODISARM == 0
        && !stack.disabled()
        && stack.sp < rsp
        && rsp - stack.sp <= stack.size
}

/// Ends the process by `SIGSEGV` with a core: a frame that failed, a bad `rt_sigreturn`.
fn segv(ctx: &mut ThreadContext) {
    proc::exit_group(
        ctx,
        ExitStatus::Signaled {
            signo: SIGSEGV,
            core: true,
        },
    );
}

/// The image the sentry makes itself when the switcher cannot: the state, the software area at
/// 464, and the magic after the image.
fn fpu_image(ctx: &ThreadContext, size: usize) -> SysResult<Vec<u8>> {
    let host = ctx.kernel.host();
    let mut image = vec![0u8; size + 4];
    host.fpu_get(&mut image[..size])?;
    if size >= SW_AREA + 20 {
        let ext = (size + 4) as u32;
        image[SW_AREA..SW_AREA + 4].copy_from_slice(&FP_XSTATE_MAGIC1.to_ne_bytes());
        image[SW_AREA + 4..SW_AREA + 8].copy_from_slice(&ext.to_ne_bytes());
        image[SW_AREA + 8..SW_AREA + 16].copy_from_slice(&host.xfeatures().to_ne_bytes());
        image[SW_AREA + 16..SW_AREA + 20].copy_from_slice(&(size as u32).to_ne_bytes());
    }
    image[size..size + 4].copy_from_slice(&FP_XSTATE_MAGIC2.to_ne_bytes());
    Ok(image)
}

/// Makes an FPU operation now with the host's calls.
fn fpu_now(ctx: &ThreadContext, op: FrameFpu) -> SysResult<()> {
    let host = ctx.kernel.host();
    match op {
        FrameFpu::Save { addr, size } => {
            let image = fpu_image(ctx, size.saturating_sub(4))?;
            ctx.space.write(addr, &image)?;
            host.fpu_set(None)
        }
        FrameFpu::Restore { addr } => {
            let size = host.fpu_size()?;
            let mut image = vec![0u8; size];
            ctx.space.read(addr, &mut image)?;
            host.fpu_set(Some(&image))
        }
        FrameFpu::Init => host.fpu_set(None),
    }
}

/// Settles the FPU operation an earlier frame left for the enter: it is made now. A failure ends
/// the process; answers whether the thread goes on.
pub fn settle_fpu(ctx: &mut ThreadContext) -> bool {
    let Some(op) = ctx.space.take_fpu() else {
        return true;
    };
    if fpu_now(ctx, op).is_err() {
        segv(ctx);
        return false;
    }
    true
}

/// Leaves `op` for the next enter, or makes it now.
fn fpu_op(ctx: &ThreadContext, op: FrameFpu) -> SysResult<()> {
    if ctx.space.defer_fpu(op) {
        return Ok(());
    }
    fpu_now(ctx, op)
}

/// Where a frame goes: `(frame, fpstate, on, entering)`, or `None` for a frame that fails.
pub fn place(
    stack: &AltStack,
    rsp: u64,
    flags: u64,
    fpu_size: u64,
) -> Option<(u64, u64, bool, bool)> {
    let on = on_stack(stack, rsp);
    let entering = flags & SA_ONSTACK != 0 && !stack.disabled() && !on;
    let sp = if entering {
        stack.sp.checked_add(stack.size)?
    } else {
        rsp.checked_sub(RED_ZONE)?
    };
    let fpstate = sp.checked_sub(fpu_size + 4)? & !63;
    let frame = (fpstate.checked_sub(FRAME_FIXED)? & !15).checked_sub(8)?;
    if (on || entering) && !(stack.sp < frame && frame - stack.sp <= stack.size) {
        return None;
    }
    Some((frame, fpstate, on, entering))
}

fn put(b: &mut [u8], at: usize, v: u64) {
    b[at..at + 8].copy_from_slice(&v.to_ne_bytes());
}

fn word(b: &[u8], at: usize) -> u64 {
    let mut w = [0u8; 8];
    w.copy_from_slice(&b[at..at + 8]);
    u64::from_ne_bytes(w)
}

/// The general registers in the frame's order, from offset 48: `r8` to `r15`, `rdi`, `rsi`,
/// `rbp`, `rbx`, `rdx`, `rax`, `rcx`, `rsp`, `rip`, `eflags`.
fn frame_regs(r: &Regs) -> [u64; 18] {
    [
        r.r8, r.r9, r.r10, r.r11, r.r12, r.r13, r.r14, r.r15, r.rdi, r.rsi, r.rbp, r.rbx, r.rdx,
        r.rax, r.rcx, r.rsp, r.rip, r.rflags,
    ]
}

/// The 440 fixed bytes of a frame.
pub fn frame_bytes(
    regs: &Regs,
    info: &SigInfo,
    action: &SigAction,
    stack: &AltStack,
    on: bool,
    old_mask: u64,
    fpstate: u64,
) -> [u8; FRAME_FIXED as usize] {
    let mut b = [0u8; FRAME_FIXED as usize];
    put(&mut b, 0, action.restorer);
    put(&mut b, 8, UC_FLAGS);
    put(&mut b, 24, stack.sp);
    let flags = if on { SS_ONSTACK } else { stack.flags };
    b[32..36].copy_from_slice(&flags.to_ne_bytes());
    put(&mut b, 40, stack.size);
    for (i, w) in frame_regs(regs).iter().enumerate() {
        put(&mut b, 48 + i * 8, *w);
    }
    put(&mut b, 192, SEGMENTS);
    if info.has(super::MARK_FORCED) {
        put(&mut b, 200, info.error);
        put(&mut b, 208, u64::from(info.trap));
        if info.trap == 14 {
            put(&mut b, 224, info.addr);
        }
    }
    put(&mut b, 216, old_mask);
    put(&mut b, 232, fpstate);
    put(&mut b, 304, old_mask);
    b[312..440].copy_from_slice(&info.to_bytes());
    b
}

/// Builds the frame of a handler. A frame that fails ends the process by `SIGSEGV` with a core.
pub(crate) fn build(ctx: &mut ThreadContext, info: &SigInfo, action: &SigAction) {
    if action.flags & SA_RESTORER == 0 {
        segv(ctx);
        return;
    }
    if !settle_fpu(ctx) {
        return;
    }
    let Ok(fpu_size) = ctx.kernel.host().fpu_size() else {
        segv(ctx);
        return;
    };
    let stack = *ctx.thread.signals.altstack.lock();
    let Some((frame, fpstate, on, _)) = place(&stack, ctx.regs.rsp, action.flags, fpu_size as u64)
    else {
        segv(ctx);
        return;
    };
    let blocked = ctx.thread.signals.blocked.load(Ordering::SeqCst);
    let old = ctx.signals.saved_mask.take().unwrap_or(blocked);
    let bytes = frame_bytes(&ctx.regs, info, action, &stack, on, old, fpstate);
    let traced = ctx.thread.work() & WORK_TRACE_MASK != 0;
    let save = FrameFpu::Save {
        addr: fpstate,
        size: fpu_size + 4,
    };
    let written = if !traced && ctx.space.defer_fpu(save) {
        if ctx.space.defer_write(frame, &bytes) {
            Ok(())
        } else {
            ctx.space.write(frame, &bytes)
        }
    } else {
        fpu_image(ctx, fpu_size)
            .and_then(|image| ctx.space.write(fpstate, &image))
            .and_then(|()| ctx.space.write(frame, &bytes))
            .and_then(|()| ctx.kernel.host().fpu_set(None))
    };
    if written.is_err() {
        segv(ctx);
        return;
    }
    let mut mask = blocked | action.mask;
    if action.flags & SA_NODEFER == 0 {
        mask |= bit(info.signo);
    }
    ctx.thread
        .signals
        .blocked
        .store(mask & !UNBLOCKABLE, Ordering::SeqCst);
    ctx.regs.rsp = frame;
    ctx.regs.rip = action.handler;
    ctx.regs.rdi = u64::from(info.signo);
    ctx.regs.rsi = frame + 312;
    ctx.regs.rdx = frame + 8;
    ctx.regs.rax = 0;
    ctx.regs.rflags &= !HANDLER_CLEARS;
    if stack.flags & SS_AUTODISARM != 0 {
        *ctx.thread.signals.altstack.lock() = AltStack::default();
    }
}

/// The checks of a new alternate stack at `rsp`: answers the stack to store.
fn checked_stack(old: &AltStack, new: AltStack, rsp: u64) -> SysResult<AltStack> {
    if on_stack(old, rsp) {
        return Err(Errno::EPERM);
    }
    let mode = new.flags & !SS_AUTODISARM;
    if mode != 0 && mode != SS_ONSTACK && mode != SS_DISABLE {
        return Err(Errno::EINVAL);
    }
    if mode == SS_DISABLE {
        return Ok(AltStack {
            sp: 0,
            flags: new.flags,
            size: 0,
        });
    }
    if new.size < MINSIGSTKSZ {
        return Err(Errno::ENOMEM);
    }
    Ok(new)
}

/// `rt_sigreturn()`.
pub(crate) fn rt_sigreturn(ctx: &mut ThreadContext) -> SysResult<u64> {
    ctx.signals.restart = None;
    let rsp = ctx.regs.rsp;
    if rsp < 8 {
        segv(ctx);
        return Err(Errno::EFAULT);
    }
    let mut uc = [0u8; UCONTEXT_SIZE];
    if read_bytes(ctx, rsp, &mut uc).is_err() {
        segv(ctx);
        return Err(Errno::EFAULT);
    }
    let w: [u64; 18] = std::array::from_fn(|i| word(&uc, 40 + i * 8));
    let r = &mut ctx.regs;
    [
        r.r8, r.r9, r.r10, r.r11, r.r12, r.r13, r.r14, r.r15, r.rdi, r.rsi, r.rbp, r.rbx, r.rdx,
        r.rax, r.rcx, r.rsp, r.rip,
    ] = std::array::from_fn(|i| w[i]);
    r.rflags = loaded_rflags(w[17]);
    let mask = word(&uc, 296);
    ctx.thread
        .signals
        .blocked
        .store(mask & !UNBLOCKABLE, Ordering::SeqCst);
    let stack = AltStack::from_bytes(&uc[16..40]);
    {
        let mut kept = ctx.thread.signals.altstack.lock();
        if let Ok(s) = checked_stack(&kept, stack, ctx.regs.rsp) {
            *kept = s;
        }
    }
    let fpstate = word(&uc, 224);
    let op = if fpstate == 0 {
        FrameFpu::Init
    } else {
        FrameFpu::Restore { addr: fpstate }
    };
    if !settle_fpu(ctx) {
        return Err(Errno::EFAULT);
    }
    if fpu_op(ctx, op).is_err() {
        segv(ctx);
        return Err(Errno::EFAULT);
    }
    let rax = ctx.regs.rax;
    ctx.set_final_rax(rax);
    Ok(rax)
}

/// `sigaltstack(ss, old_ss)`.
pub(crate) fn sigaltstack(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (ss, old_ss) = (ctx.arg(0), ctx.arg(1));
    let new = if ss != 0 {
        let mut b = [0u8; 24];
        read_bytes(ctx, ss, &mut b)?;
        Some(AltStack::from_bytes(&b))
    } else {
        None
    };
    let rsp = ctx.regs.rsp;
    let old = *ctx.thread.signals.altstack.lock();
    if let Some(n) = new {
        let s = checked_stack(&old, n, rsp)?;
        *ctx.thread.signals.altstack.lock() = s;
    }
    if old_ss != 0 {
        write_out(ctx, old_ss, &old.to_bytes(old.read_flags(rsp)))?;
    }
    Ok(0)
}
