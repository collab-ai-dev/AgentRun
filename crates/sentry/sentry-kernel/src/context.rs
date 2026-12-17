//! The context of a tenant thread: it lives on its sentry thread's stack and is never shared.

use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

use crate::account::CallMetrics;
use crate::kernel::Kernel;
use crate::platform::{Errno, Host, Regs, Space};
use crate::task::cred::Credentials;
use crate::task::{Process, Thread};
use crate::{exec, fs, futex, io, ipc, mm, net, proc, pseudo, ptrace, signals, time};

/// The call being served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallState {
    /// The number being served.
    pub nr: u64,
    /// The original `rax`: the call number in a call, `u64::MAX` outside one.
    pub orig_rax: u64,
}

/// The result of the call being served.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResultState {
    /// The handler wrote `rax` itself.
    pub rax_final: bool,
    /// The thread ends after this call.
    pub ends: bool,
    /// The restart code (512 to 516) of the last call, 0 for none.
    pub restart: u16,
}

/// The carried call of the next enter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Carry {
    /// A call is armed for the next enter.
    pub armed: bool,
    /// Two descriptor numbers held for it, -1 for none.
    pub held: [i32; 2],
    /// Serve the call again with no carry.
    pub serve_yourself: bool,
    /// The error that stands for the answer of the first request of a redo.
    pub standing_error: Option<Errno>,
    /// The byte count of a carried call that moved fewer bytes than the application takes whole.
    pub standing_count: Option<u64>,
}

impl Default for Carry {
    fn default() -> Carry {
        Carry {
            armed: false,
            held: [-1, -1],
            serve_yourself: false,
            standing_error: None,
            standing_count: None,
        }
    }
}

/// The answers the thread published, as bits.
pub mod published {
    pub const PROCESS_ID: u8 = 1;
    pub const THREAD_ID: u8 = 2;
    pub const YIELD: u8 = 4;
    pub const FUTEX: u8 = 8;
    pub const FILE_CALLS: u8 = 16;
    pub const SINK_WRITE: u8 = 32;
}

/// The thread's published answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answers {
    pub enabled: bool,
    pub published: u8,
}

/// Which identity the sentry thread wears for the guest kernel's file checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worn {
    /// The sentry's own.
    Own,
    /// The tenant thread's, at this generation of its credentials.
    Tenant { generation: u64 },
    /// Unknown: a reused host thread, or a failed change. The next call wears it again.
    Unknown,
}

/// A tenant thread's context.
pub struct ThreadContext {
    pub kernel: Arc<Kernel>,
    pub thread: Arc<Thread>,
    pub process: Arc<Process>,
    pub space: Arc<dyn Space>,
    pub regs: Regs,
    pub call: CallState,
    /// A reusable buffer.
    pub buf: Vec<u8>,
    /// System call exits not yet added to the totals.
    pub(crate) uncounted: u32,
    /// The call-metrics table, made at the first counted call.
    pub(crate) metrics: Option<Box<CallMetrics>>,
    /// The metrics switches as the thread last read them.
    pub(crate) switches: u8,
    pub result: ResultState,
    pub carry: Carry,
    /// The kinds of the files of the call being served, while a file has `O_ASYNC`.
    pub file_kinds: u8,
    pub answers: Answers,
    pub worn: Worn,
    /// The thread's credentials kept between calls, with the generation they were read at.
    pub creds_kept: Option<(u64, Arc<Credentials>)>,
    // The subsystems' parts.
    pub proc: proc::ContextPart,
    pub exec: exec::ContextPart,
    pub mm: mm::ContextPart,
    pub fs: fs::ContextPart,
    pub signals: signals::ContextPart,
    pub time: time::ContextPart,
    pub futex: futex::ContextPart,
    pub ptrace: ptrace::ContextPart,
    pub io: io::ContextPart,
    pub pseudo: pseudo::ContextPart,
    pub net: net::ContextPart,
    pub ipc: ipc::ContextPart,
}

impl ThreadContext {
    pub fn new(
        kernel: Arc<Kernel>,
        thread: Arc<Thread>,
        process: Arc<Process>,
        space: Arc<dyn Space>,
    ) -> ThreadContext {
        let switches = kernel.stats.calls.switches();
        ThreadContext {
            kernel,
            thread,
            process,
            space,
            regs: Regs::default(),
            call: CallState {
                nr: 0,
                orig_rax: u64::MAX,
            },
            buf: Vec::new(),
            uncounted: 0,
            metrics: None,
            switches,
            result: ResultState::default(),
            carry: Carry::default(),
            file_kinds: 0,
            answers: Answers::default(),
            worn: Worn::Unknown,
            creds_kept: None,
            proc: proc::ContextPart::default(),
            exec: exec::ContextPart::default(),
            mm: mm::ContextPart::default(),
            fs: fs::ContextPart::default(),
            signals: signals::ContextPart::default(),
            time: time::ContextPart::default(),
            futex: futex::ContextPart::default(),
            ptrace: ptrace::ContextPart::default(),
            io: io::ContextPart::default(),
            pseudo: pseudo::ContextPart::default(),
            net: net::ContextPart::default(),
            ipc: ipc::ContextPart::default(),
        }
    }

    /// The host.
    pub fn host(&self) -> &Arc<dyn Host> {
        self.kernel.host()
    }

    /// System call argument `i` (0 to 5): `rdi rsi rdx r10 r8 r9`, all 64 bits.
    pub fn arg(&self, i: usize) -> u64 {
        self.regs.args().get(i).copied().unwrap_or(0)
    }

    /// Argument `i` read as an `int`: the low 32 bits.
    pub fn arg_i32(&self, i: usize) -> i32 {
        self.arg(i) as u32 as i32
    }

    /// Argument `i` read as an `unsigned int`: the low 32 bits.
    pub fn arg_u32(&self, i: usize) -> u32 {
        self.arg(i) as u32
    }

    /// The thread's credentials: the kept ones while their generation stands, else read now. A
    /// change commits the new credentials before it raises the generation, so kept credentials
    /// whose generation is current are the thread's.
    #[inline]
    pub fn creds(&self) -> CredsRef<'_> {
        if let Some((generation, creds)) = &self.creds_kept
            && *generation == self.thread.creds.generation()
        {
            return CredsRef::Kept(creds);
        }
        CredsRef::Read(self.thread.creds.get())
    }

    /// Keeps the thread's current credentials between calls.
    pub fn keep_creds(&mut self) {
        let generation = self.thread.creds.generation();
        self.creds_kept = Some((generation, self.thread.creds.get()));
    }

    /// Sets `rax` and marks it final: the finish leaves it as it is.
    pub fn set_final_rax(&mut self, rax: u64) {
        self.regs.rax = rax;
        self.result.rax_final = true;
    }
}

/// The thread's credentials as a call reads them: borrowed from the context's kept copy, or read
/// now (no copy was kept, or the generation moved).
#[derive(Debug)]
pub enum CredsRef<'a> {
    Kept(&'a Arc<Credentials>),
    Read(Arc<Credentials>),
}

impl CredsRef<'_> {
    /// The credentials as an `Arc` of their own.
    pub fn to_arc(&self) -> Arc<Credentials> {
        match self {
            CredsRef::Kept(c) => Arc::clone(c),
            CredsRef::Read(c) => Arc::clone(c),
        }
    }
}

impl Deref for CredsRef<'_> {
    type Target = Credentials;

    fn deref(&self) -> &Credentials {
        match self {
            CredsRef::Kept(c) => c,
            CredsRef::Read(c) => c,
        }
    }
}

impl fmt::Debug for ThreadContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThreadContext")
            .field("thread", &self.thread)
            .field("process", &self.process)
            .field("call", &self.call)
            .field("result", &self.result)
            .finish()
    }
}
