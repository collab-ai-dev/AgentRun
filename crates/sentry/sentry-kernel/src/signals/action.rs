//! Signal actions: the table of 64 actions behind its sharing slot, `rt_sigaction`, and the
//! reset at exec.

use std::sync::Arc;

use super::{
    DefaultAction, SIGKILL, SIGSTOP, default_action, discard_everywhere, read_bytes, write_out,
};
use crate::context::ThreadContext;
use crate::lock::{Lock, Slot};
use crate::platform::{Errno, SysResult};
use crate::task::Process;
use crate::task::pending::{SIGMAX, bit};

pub const SIG_DFL: u64 = 0;
pub const SIG_IGN: u64 = 1;

pub const SA_NOCLDSTOP: u64 = 1;
pub const SA_NOCLDWAIT: u64 = 2;
pub const SA_SIGINFO: u64 = 4;
pub const SA_EXPOSE_TAGBITS: u64 = 0x800;
pub const SA_RESTORER: u64 = 0x0400_0000;
pub const SA_ONSTACK: u64 = 0x0800_0000;
pub const SA_RESTART: u64 = 0x1000_0000;
pub const SA_NODEFER: u64 = 0x4000_0000;
pub const SA_RESETHAND: u64 = 0x8000_0000;
/// Every flag an action keeps.
pub const SA_KNOWN: u64 = SA_NOCLDSTOP
    | SA_NOCLDWAIT
    | SA_SIGINFO
    | SA_EXPOSE_TAGBITS
    | SA_RESTORER
    | SA_ONSTACK
    | SA_RESTART
    | SA_NODEFER
    | SA_RESETHAND;

/// `SIGKILL` and `SIGSTOP`, which no mask holds.
pub const UNBLOCKABLE: u64 = bit(SIGKILL) | bit(SIGSTOP);

/// One action, as `struct sigaction` of the kernel lays it out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SigAction {
    pub handler: u64,
    pub flags: u64,
    pub restorer: u64,
    pub mask: u64,
}

impl SigAction {
    /// The kernel's 32 bytes: handler, flags, restorer, mask.
    pub fn to_bytes(&self) -> [u8; 32] {
        let mut b = [0u8; 32];
        b[0..8].copy_from_slice(&self.handler.to_ne_bytes());
        b[8..16].copy_from_slice(&self.flags.to_ne_bytes());
        b[16..24].copy_from_slice(&self.restorer.to_ne_bytes());
        b[24..32].copy_from_slice(&self.mask.to_ne_bytes());
        b
    }

    pub fn from_bytes(b: &[u8; 32]) -> SigAction {
        let word = |i: usize| {
            let mut w = [0u8; 8];
            w.copy_from_slice(&b[i * 8..i * 8 + 8]);
            u64::from_ne_bytes(w)
        };
        SigAction {
            handler: word(0),
            flags: word(1),
            restorer: word(2),
            mask: word(3),
        }
    }

    /// Whether the action of `signo` ignores it: `SIG_IGN`, or the default of a signal whose
    /// default ignores or continues.
    pub fn ignores(&self, signo: u32) -> bool {
        match self.handler {
            SIG_IGN => true,
            SIG_DFL => matches!(
                default_action(signo),
                DefaultAction::Ignore | DefaultAction::Continue
            ),
            _ => false,
        }
    }

    /// Whether a handler of the application runs.
    pub const fn handles(&self) -> bool {
        self.handler != SIG_DFL && self.handler != SIG_IGN
    }
}

/// The table: index 1 to 64.
#[derive(Clone, Debug)]
pub struct Actions(pub [SigAction; 65]);

impl Default for Actions {
    fn default() -> Actions {
        Actions([SigAction::default(); 65])
    }
}

impl Actions {
    pub fn get(&self, signo: u32) -> SigAction {
        self.0.get(signo as usize).copied().unwrap_or_default()
    }

    /// The reset of an exec: an action that does not ignore becomes the default; an ignoring one
    /// keeps `SIG_IGN` with its flags, mask and restorer cleared.
    pub fn reset_for_exec(&mut self) {
        for a in self.0.iter_mut() {
            *a = if a.handler == SIG_IGN {
                SigAction {
                    handler: SIG_IGN,
                    ..SigAction::default()
                }
            } else {
                SigAction::default()
            };
        }
    }
}

/// The sharing slot of a process's actions (`CLONE_SIGHAND` shares it).
pub type ActionSlot = Slot<Lock<Actions>>;

/// A new slot of default actions.
pub fn new_actions() -> ActionSlot {
    Slot::new(Arc::new(Lock::new(Actions::default())))
}

/// The action of `signo` in `process`, read once.
#[track_caller]
pub fn action_of(process: &Process, signo: u32) -> SigAction {
    let table = process.signals.actions.get();
    table.lock().get(signo)
}

/// `rt_sigaction(signo, act, oldact, size)`.
pub(crate) fn rt_sigaction(ctx: &mut ThreadContext) -> SysResult<u64> {
    let signo = ctx.arg_u32(0);
    let act = ctx.arg(1);
    let oldact = ctx.arg(2);
    if ctx.arg(3) != 8 {
        return Err(Errno::EINVAL);
    }
    let new = if act != 0 {
        let mut b = [0u8; 32];
        read_bytes(ctx, act, &mut b)?;
        Some(SigAction::from_bytes(&b))
    } else {
        None
    };
    if signo == 0 || signo > SIGMAX || (new.is_some() && (signo == SIGKILL || signo == SIGSTOP)) {
        return Err(Errno::EINVAL);
    }
    let table = ctx.process.signals.actions.get();
    let (old, ignores) = {
        let mut t = table.lock();
        let old = t.get(signo);
        let mut ignores = false;
        if let Some(mut a) = new {
            a.flags &= SA_KNOWN;
            a.mask &= !UNBLOCKABLE;
            ignores = a.ignores(signo);
            t.0[signo as usize] = a;
        }
        (old, ignores)
    };
    drop(table);
    if ignores {
        discard_everywhere(&ctx.process, bit(signo));
    }
    if oldact != 0 {
        write_out(ctx, oldact, &old.to_bytes())?;
    }
    Ok(0)
}
