//! The sentry's own filter: one classic BPF program, installed with `PR_SET_NO_NEW_PRIVS` and
//! `SECCOMP_FILTER_FLAG_TSYNC` at every start, confined or not. It permits calls only from the
//! sentry's own text, and of those only the listed ones with their arguments.
//!
//! The layout, for a text inside one 4 GiB window: 0-2 the architecture; 3-10 the source check;
//! 11-13 the number and the x32 bit; 14-115 the frequent argument checks; 116-207 the table of 92
//! numbers; 208 a jump over the allow; 209 the allow; 210-685 the rare checks; 686 the refuse; the
//! tail from 687: the vDSO clock rule (8 instructions) when the vDSO range is known, then kill.
//! What the start closes of the guest's sockets is not listed, and the program is that much
//! shorter.

use agentrun_aspace_sys::request;
use agentrun_sentry_kernel::io::ioctl::SIOCGSTAMP;
use agentrun_sentry_kernel::net::Features;
use agentrun_sentry_kernel::net::options::{Call as OptionCall, filter_pairs};

use super::blocks::{SocketKind, no_bit_of, one_of, options, socket};
use super::bpf::{
    ALLOW, ARCH_X86_64, Builder, ENOSYS, ERRNO, Insn, JEQ, JGE, JGT, JSET, KILL_PROCESS, Label,
    OFF_ARCH, OFF_IP_HI, OFF_IP_LO, OFF_NR, To, TooFar, X32_BIT, off_arg,
};

/// Call numbers the filter names.
pub mod nr {
    pub const READ: u32 = 0;
    pub const WRITE: u32 = 1;
    pub const CLOSE: u32 = 3;
    pub const FSTAT: u32 = 5;
    pub const MMAP: u32 = 9;
    pub const MPROTECT: u32 = 10;
    pub const IOCTL: u32 = 16;
    pub const MADVISE: u32 = 28;
    pub const GETPID: u32 = 39;
    pub const SOCKET: u32 = 41;
    pub const SENDTO: u32 = 44;
    pub const SENDMSG: u32 = 46;
    pub const SOCKETPAIR: u32 = 53;
    pub const SETSOCKOPT: u32 = 54;
    pub const GETSOCKOPT: u32 = 55;
    pub const CLONE: u32 = 56;
    pub const EXECVE: u32 = 59;
    pub const FCNTL: u32 = 72;
    pub const SETPRIORITY: u32 = 141;
    pub const SCHED_RR_GET_INTERVAL: u32 = 148;
    pub const PRCTL: u32 = 157;
    pub const FUTEX: u32 = 202;
    pub const CLOCK_GETTIME: u32 = 228;
    pub const MKNODAT: u32 = 259;
    pub const FALLOCATE: u32 = 285;
    pub const EVENTFD2: u32 = 290;
    pub const DUP3: u32 = 292;
    pub const PIPE2: u32 = 293;
    pub const RENAMEAT2: u32 = 316;
    pub const MEMFD_CREATE: u32 = 319;
    pub const MEMBARRIER: u32 = 324;
    pub const CLONE3: u32 = 435;
}

/// The 92 allowed numbers, hottest first.
pub const TABLE: [u32; 92] = [
    0, 1, 271, 5, 437, 3, 11, 25, 12, 24, // read .. sched_yield
    13, 14, 289, 15, 131, 219, 273, 218, 186, 60, // rt_sigaction .. exit
    231, 228, 229, 159, 98, 318, 99, 204, 203, 222, // exit_group .. timer_create
    223, 224, 226, 17, 18, 8, 74, 306, 75, 277, // timer_settime .. sync_file_range
    77, 76, 221, 73, 326, 40, 275, 276, 217, 262, // ftruncate .. newfstatat
    138, 267, 258, 263, 266, 265, 260, 452, 93, 91, // fstatfs .. fchmod
    280, 190, 193, 196, 199, 188, 191, 194, 197, 283, // utimensat .. timerfd_create
    286, 287, 291, 233, 281, 294, 254, 255, 49, 50, // timerfd_settime .. listen
    288, 42, 47, 48, 51, 52, 303, 439, 126, 116, 122, 123, // accept4 .. setfsgid
];

/// The 46 `ioctl` requests, in their order: 22 of the switcher, then the terminal, file and
/// network reads the sentry makes itself. No request makes an enter.
pub const IOCTL_REQUESTS: [u32; 46] = [
    request::READ,
    request::WRITE,
    request::MMAP,
    request::MUNMAP,
    request::MPROTECT,
    request::MADVISE,
    request::MREMAP,
    request::FPU_GET,
    request::FPU_SET,
    request::KICK,
    request::CLONE,
    request::STAT,
    request::CREATE,
    request::IO,
    request::ATOMIC,
    request::SET_EXE,
    request::HANDLE,
    request::PATH_STATX,
    request::BIND,
    request::ATTACH,
    request::FUTEX_TABLE,
    request::TASK_STATE,
    0x541B,
    0x5411,
    0x5413,
    0xC020_660B,
    0x8008_6601,
    0x4008_6602,
    0x801C_581F,
    0x401C_5820,
    0x8906,
    0x8910,
    0x8913,
    0x8915,
    0x8917,
    0x8919,
    0x891B,
    0x891D,
    0x8921,
    0x8927,
    0x8933,
    0x8942,
    0x8970,
    0x8912,
    0x8905,
    0x894B,
];

/// The five `futex` operations: `FUTEX_WAIT | FUTEX_PRIVATE_FLAG` (the park), `FUTEX_WAKE |
/// FUTEX_PRIVATE_FLAG` (the unpark), `FUTEX_WAIT_BITSET | FUTEX_PRIVATE_FLAG` (the standard
/// library's waits), and the shared `FUTEX_WAIT` and `FUTEX_WAKE` of the C library. No PI or
/// requeue operation.
pub const FUTEX_OPS: [u32; 5] = [128, 129, 137, 0, 1];

/// The 14 `fcntl` commands, in their order.
pub const FCNTL_COMMANDS: [u32; 14] = [3, 4, 1030, 2, 5, 6, 1031, 1032, 1033, 1034, 1, 0, 15, 10];

/// The flags no send of the sentry has: all but those the socket calls take. `MSG_ZEROCOPY` and
/// `MSG_FASTOPEN` are among them, and so is every flag a later kernel adds.
pub const fn send_refused(features: &Features) -> u32 {
    !(features.send_flags() as u32)
}

/// The `ioctl` requests of the sentry. Where the start closed urgent data `SIOCATMARK` stays: a
/// peer may send some all the same, and a receive of the sentry asks whether it stands at it.
fn requests(features: &Features) -> Vec<u32> {
    let closed = |request: u32| request == SIOCGSTAMP && !features.socket_timestamps;
    IOCTL_REQUESTS.into_iter().filter(|r| !closed(*r)).collect()
}

/// `PROT_EXEC`.
pub const PROT_EXEC: u32 = 4;
/// The `mmap` flags the sentry refuses itself: `MAP_HUGETLB`, `MAP_GROWSDOWN`, `MAP_LOCKED`,
/// `MAP_32BIT`, `MAP_SYNC`.
pub const MMAP_REFUSED: u32 = 0xC_2140;
/// The flags of musl's thread creation, the one `clone` the sentry makes after its start.
pub const THREAD_CLONE: u32 = 0x7D_0F00;

/// The nine socket kinds the sentry makes.
pub const SOCKET_KINDS: [SocketKind; 9] = [
    SocketKind {
        family: 1,
        ty: 1,
        protocols: None,
    },
    SocketKind {
        family: 1,
        ty: 2,
        protocols: None,
    },
    SocketKind {
        family: 1,
        ty: 5,
        protocols: None,
    },
    SocketKind {
        family: 2,
        ty: 1,
        protocols: Some(&[0, 6]),
    },
    SocketKind {
        family: 2,
        ty: 2,
        protocols: Some(&[0, 17, 1]),
    },
    SocketKind {
        family: 10,
        ty: 1,
        protocols: Some(&[0, 6]),
    },
    SocketKind {
        family: 10,
        ty: 2,
        protocols: Some(&[0, 17, 58]),
    },
    SocketKind {
        family: 16,
        ty: 3,
        protocols: Some(&[0]),
    },
    SocketKind {
        family: 16,
        ty: 2,
        protocols: Some(&[0]),
    },
];

/// The verdict of a refused call: a kill, or a trap in the build that reports refused calls.
pub const REFUSE: u32 = if cfg!(feature = "report-refused-calls") {
    super::bpf::TRAP
} else {
    KILL_PROCESS
};

/// An address range `[start, end)`.
pub type Range = (u64, u64);

/// The vDSO range gets its rule only when it is a range inside one 4 GiB window.
pub fn vdso_rule_range(vdso: Option<Range>) -> Option<Range> {
    vdso.filter(|&(s, e)| s < e && (s >> 32) == ((e - 1) >> 32))
}

/// Builds the sentry's filter for a text `[start, end)`, the vDSO range when known, and what the
/// start leaves open of the guest's sockets.
pub fn program(
    text: Range,
    vdso: Option<Range>,
    features: &Features,
    refuse: u32,
) -> Result<Vec<Insn>, TooFar> {
    let mut b = Builder::new();
    let tail = b.label();
    // 0-2: the architecture.
    let arch_ok = b.label();
    b.load(OFF_ARCH);
    b.jump(JEQ, ARCH_X86_64, To::Label(arch_ok), To::Next);
    b.ret(KILL_PROCESS);
    b.place(arch_ok);
    // 3-10 (or 3-12 for a text across two windows): the source.
    source_check(&mut b, text, tail);
    // 11-13: the number and the x32 bit.
    let not_x32 = b.label();
    b.load(OFF_NR);
    b.jump(JSET, X32_BIT, To::Next, To::Label(not_x32));
    b.ret(KILL_PROCESS);
    b.place(not_x32);
    // 14-115: the frequent checks.
    one_of(&mut b, nr::IOCTL, 1, u32::MAX, &requests(features), refuse);
    one_of(&mut b, nr::FUTEX, 1, u32::MAX, &FUTEX_OPS, refuse);
    no_bit_of(&mut b, nr::SENDMSG, 2, send_refused(features), refuse);
    no_bit_of(&mut b, nr::SENDTO, 3, send_refused(features), refuse);
    mmap(&mut b, refuse);
    no_bit_of(&mut b, nr::MPROTECT, 2, PROT_EXEC, refuse);
    one_of(&mut b, nr::FCNTL, 1, u32::MAX, &FCNTL_COMMANDS, refuse);
    // 116-207: the table; 208: over the allow; 209: the allow.
    let allow = b.label();
    let rare = b.label();
    for &n in &TABLE {
        b.jump(JEQ, n, To::Label(allow), To::Next);
    }
    b.ja(rare);
    b.place(allow);
    b.ret(ALLOW);
    b.place(rare);
    // 210-685: the rare checks.
    one_of(&mut b, nr::CLONE, 0, u32::MAX, &[THREAD_CLONE], refuse);
    one_of(&mut b, nr::SOCKETPAIR, 0, u32::MAX, &[1], refuse);
    one_of(&mut b, nr::MADVISE, 2, u32::MAX, &[4, 8], refuse);
    socket(&mut b, nr::SOCKET, &SOCKET_KINDS, refuse);
    one_of(
        &mut b,
        nr::MKNODAT,
        2,
        0o170_000,
        &[0, 0o100_000, 0o010_000, 0o140_000],
        refuse,
    );
    no_bit_of(&mut b, nr::FALLOCATE, 1, !0x13, refuse);
    no_bit_of(&mut b, nr::RENAMEAT2, 4, !0x3, refuse);
    one_of(&mut b, nr::SETPRIORITY, 0, u32::MAX, &[0], refuse);
    one_of(&mut b, nr::MEMBARRIER, 0, u32::MAX, &[1], refuse);
    one_of(&mut b, nr::PRCTL, 0, u32::MAX, &[29], refuse);
    one_of(&mut b, nr::SCHED_RR_GET_INTERVAL, 0, u32::MAX, &[0], refuse);
    one_of(&mut b, nr::DUP3, 2, u32::MAX, &[0x8_0000], refuse);
    no_bit_of(&mut b, nr::PIPE2, 1, !(0x8_0000 | 0x800 | 0x4000), refuse);
    no_bit_of(&mut b, nr::EVENTFD2, 1, !(0x8_0000 | 0x800 | 0x1), refuse);
    no_bit_of(&mut b, nr::MEMFD_CREATE, 1, !0x3, refuse);
    options(
        &mut b,
        nr::SETSOCKOPT,
        &filter_pairs(OptionCall::Set, features),
        refuse,
    );
    options(
        &mut b,
        nr::GETSOCKOPT,
        &filter_pairs(OptionCall::Get, features),
        refuse,
    );
    // 686: anything else.
    b.ret(refuse);
    // The tail: a call from outside the text.
    b.place(tail);
    if let Some((start, end)) = vdso_rule_range(vdso) {
        let kill = b.label();
        b.load(OFF_IP_HI);
        b.jump(JEQ, (start >> 32) as u32, To::Next, To::Label(kill));
        b.load(OFF_IP_LO);
        b.jump(JGE, start as u32, To::Next, To::Label(kill));
        b.jump(JGT, (end - 1) as u32, To::Label(kill), To::Next);
        b.load(OFF_NR);
        b.jump(JEQ, nr::CLOCK_GETTIME, To::Next, To::Label(kill));
        b.ret(ERRNO | ENOSYS);
        b.place(kill);
    }
    b.ret(KILL_PROCESS);
    b.build()
}

/// The source check: the instruction pointer, as two 32-bit words, lies in `[start, end)`; else
/// a jump to the tail. Eight instructions for a text in one window, ten across two.
fn source_check(b: &mut Builder, (start, end): Range, tail: Label) {
    let last = end.saturating_sub(1).max(start);
    let (hi_first, hi_last) = ((start >> 32) as u32, (last >> 32) as u32);
    b.load(OFF_IP_HI);
    if hi_first == hi_last {
        let a = b.label();
        b.jump(JEQ, hi_first, To::Label(a), To::Next);
        b.ja(tail);
        b.place(a);
        b.load(OFF_IP_LO);
        let c = b.label();
        b.jump(JGE, start as u32, To::Label(c), To::Next);
        b.ja(tail);
        b.place(c);
        let pass = b.label();
        b.jump(JGT, last as u32, To::Next, To::Label(pass));
        b.ja(tail);
        b.place(pass);
    } else {
        let first = b.label();
        let second = b.label();
        let pass = b.label();
        b.jump(JEQ, hi_first, To::Label(first), To::Next);
        b.jump(JEQ, hi_last, To::Label(second), To::Next);
        b.ja(tail);
        b.place(first);
        b.load(OFF_IP_LO);
        b.jump(JGE, start as u32, To::Label(pass), To::Next);
        b.ja(tail);
        b.place(second);
        b.load(OFF_IP_LO);
        b.jump(JGT, last as u32, To::Next, To::Label(pass));
        b.ja(tail);
        b.place(pass);
    }
}

/// `mmap`: `JEQ number`; load argument 2; `JSET PROT_EXEC` to refuse; load argument 3; `JSET` the
/// refused flags to refuse, else allow; refuse; allow.
fn mmap(b: &mut Builder, refuse: u32) {
    let skip = b.label();
    let refused = b.label();
    let allow = b.label();
    b.jump(JEQ, nr::MMAP, To::Next, To::Label(skip));
    b.load(off_arg(2));
    b.jump(JSET, PROT_EXEC, To::Label(refused), To::Next);
    b.load(off_arg(3));
    b.jump(JSET, MMAP_REFUSED, To::Next, To::Label(allow));
    b.place(refused);
    b.ret(refuse);
    b.place(allow);
    b.ret(ALLOW);
    b.place(skip);
}

#[cfg(test)]
#[path = "sentry.test.rs"]
mod tests;
