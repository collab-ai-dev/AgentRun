//! The plain form of the waiter's, the broker's and a helper's filters, with no source check, so
//! it holds from any address: the architecture and the x32 bit, the argument checks, a table of
//! numbers; refuse; allow.

use super::blocks::{SocketKind, one_of, socket};
use super::bpf::{
    ALLOW, ARCH_X86_64, Builder, Insn, JEQ, JSET, KILL_PROCESS, OFF_ARCH, OFF_NR, To, TooFar,
    X32_BIT,
};
use super::sentry::SOCKET_KINDS;

/// Builds a plain program: `checks` adds the argument checks.
pub fn program(checks: impl FnOnce(&mut Builder), table: &[u32]) -> Result<Vec<Insn>, TooFar> {
    let mut b = Builder::new();
    let arch_ok = b.label();
    b.load(OFF_ARCH);
    b.jump(JEQ, ARCH_X86_64, To::Label(arch_ok), To::Next);
    b.ret(KILL_PROCESS);
    b.place(arch_ok);
    let not_x32 = b.label();
    b.load(OFF_NR);
    b.jump(JSET, X32_BIT, To::Next, To::Label(not_x32));
    b.ret(KILL_PROCESS);
    b.place(not_x32);
    checks(&mut b);
    let allow = b.label();
    for &n in table {
        b.jump(JEQ, n, To::Label(allow), To::Next);
    }
    b.ret(KILL_PROCESS);
    b.place(allow);
    b.ret(ALLOW);
    b.build()
}

/// The waiter's six numbers: `wait4`, `write`, `clock_gettime`, `rt_sigreturn`, `exit_group`,
/// `exit`.
pub const WAITER_TABLE: [u32; 6] = [61, 1, 228, 15, 231, 60];

/// The waiter's filter.
pub fn waiter() -> Result<Vec<Insn>, TooFar> {
    program(|_| {}, &WAITER_TABLE)
}

/// The broker's numbers with no argument check.
pub const BROKER_TABLE: [u32; 24] = [
    47, 46, 3, 57, 218, 61, 126, 1, 186, 39, 273, 14, 15, 9, 11, 12, 28, 202, 60, 231, 430, 431,
    433, 138,
];

/// The 24 `fsmount` attribute values: `nosuid` and `nodev`, one of six time modes, any of
/// read-only and noexec.
pub fn fsmount_values() -> Vec<u32> {
    let mut out = Vec::with_capacity(24);
    for time in [0u32, 0x10, 0x20, 0x80, 0x90, 0xA0] {
        for extra in [0u32, 0x1, 0x8, 0x9] {
            out.push(0x2 | 0x4 | time | extra);
        }
    }
    out
}

/// The broker's filter; `userns` adds `setns(CLONE_NEWUSER)`, and `makes_namespaces` the
/// `unshare` of a network namespace.
pub fn broker(userns: bool, makes_namespaces: bool) -> Result<Vec<Insn>, TooFar> {
    let refuse = KILL_PROCESS;
    program(
        |b| {
            one_of(b, 56, 0, u32::MAX, &[17, 0x0120_0011], refuse);
            if makes_namespaces {
                one_of(b, 272, 0, u32::MAX, &[0x4000_0000], refuse);
            }
            one_of(b, 53, 1, !super::blocks::SOCK_FLAGS, &[5], refuse);
            socket(b, 41, &SOCKET_KINDS, refuse);
            one_of(b, 16, 1, u32::MAX, &[0x8913, 0x8914], refuse);
            one_of(b, 157, 0, u32::MAX, &[1, 38], refuse);
            one_of(b, 317, 0, u32::MAX, &[1], refuse);
            if userns {
                one_of(b, 308, 1, u32::MAX, &[0x2_0000, 0x1000_0000], refuse);
            } else {
                one_of(b, 308, 1, u32::MAX, &[0x2_0000], refuse);
            }
            one_of(b, 432, 2, u32::MAX, &fsmount_values(), refuse);
            one_of(b, 429, 4, u32::MAX, &[0x4, 0x44], refuse);
            one_of(b, 428, 2, u32::MAX, &[0x8_1001], refuse);
            one_of(b, 442, 2, u32::MAX, &[0x1000], refuse);
            one_of(b, 332, 2, u32::MAX, &[0x1000, 0x100], refuse);
            one_of(b, 166, 1, u32::MAX, &[0xA], refuse);
            one_of(b, 72, 1, u32::MAX, &[1], refuse);
        },
        &BROKER_TABLE,
    )
}

/// The socket kinds a helper makes: IPv4 and IPv6 stream and datagram, netlink route.
pub const HELPER_KINDS: [SocketKind; 6] = [
    SocketKind {
        family: 2,
        ty: 1,
        protocols: Some(&[0, 6]),
    },
    SocketKind {
        family: 2,
        ty: 2,
        protocols: Some(&[0, 17]),
    },
    SocketKind {
        family: 10,
        ty: 1,
        protocols: Some(&[0, 6]),
    },
    SocketKind {
        family: 10,
        ty: 2,
        protocols: Some(&[0, 17]),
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

/// A helper's filter.
pub fn helper() -> Result<Vec<Insn>, TooFar> {
    program(
        |b| {
            socket(b, 41, &HELPER_KINDS, KILL_PROCESS);
            one_of(b, 72, 1, u32::MAX, &[1], KILL_PROCESS);
        },
        &[47, 46, 3, 60, 231],
    )
}

#[cfg(test)]
#[path = "plain.test.rs"]
mod tests;
