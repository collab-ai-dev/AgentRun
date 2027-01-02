//! What a confined process holds beside its user: no capability in any set, no way to gain a
//! privilege by what it runs, and a filter of its system calls.
//!
//! The filter allows by default. It fails with `EPERM` what reaches the host or another process's
//! terminal past the guest's users: sockets to the host, netlink but for routing, `io_uring` (whose
//! operations no filter sees), the mount calls and the injection of terminal input. `clone3` is said
//! not to exist, since a filter cannot read its flags; each C library then uses `clone`. A call of
//! another architecture, or of x32, ends the process: its numbers mean other calls.
//!
//! The kernel remembers which calls a filter allows whatever their arguments are, and runs none of
//! it for them.

use std::sync::LazyLock;

/// One instruction of a filter, as the kernel reads it (`struct sock_filter`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Insn {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}

/// `BPF_LD | BPF_W | BPF_ABS`.
const LOAD: u16 = 0x20;
/// `BPF_JMP | BPF_JEQ | BPF_K`.
const EQUAL: u16 = 0x15;
/// `BPF_JMP | BPF_JGE | BPF_K`.
const AT_LEAST: u16 = 0x35;
/// `BPF_RET | BPF_K`.
const RETURN: u16 = 0x06;

/// `SECCOMP_RET_ALLOW`.
const ALLOW: u32 = 0x7fff_0000;
/// `SECCOMP_RET_KILL_PROCESS`.
const KILL: u32 = 0x8000_0000;
/// `SECCOMP_RET_ERRNO`.
const ERRNO: u32 = 0x0005_0000;

/// Where `seccomp_data` has the call's number, its architecture and the low word of argument `n`.
const NUMBER: u32 = 0;
const ARCHITECTURE: u32 = 4;
const fn argument(n: u32) -> u32 {
    16 + 8 * n
}

/// The bit of an x32 call's number.
const X32: u32 = 0x4000_0000;

const AF_NETLINK: u32 = 16;
const AF_VSOCK: u32 = 40;
const NETLINK_ROUTE: u32 = 0;
const TIOCSTI: u32 = 0x5412;
const TIOCLINUX: u32 = 0x541c;

/// The numbers of an architecture's calls that no other one shares.
#[derive(Clone, Copy, Debug)]
struct Machine {
    /// `AUDIT_ARCH_*`.
    audit: u32,
    has_x32: bool,
    socket: u32,
    ioctl: u32,
    mount: u32,
    umount2: u32,
    pivot_root: u32,
}

const X86_64: Machine = Machine {
    audit: 0xc000_003e,
    has_x32: true,
    socket: 41,
    ioctl: 16,
    mount: 165,
    umount2: 166,
    pivot_root: 155,
};

const AARCH64: Machine = Machine {
    audit: 0xc000_00b7,
    has_x32: false,
    socket: 198,
    ioctl: 29,
    mount: 40,
    umount2: 39,
    pivot_root: 41,
};

const HERE: Machine = if cfg!(target_arch = "aarch64") {
    AARCH64
} else {
    X86_64
};

/// Calls whose numbers every architecture shares.
const IO_URING_SETUP: u32 = 425;
const IO_URING_ENTER: u32 = 426;
const IO_URING_REGISTER: u32 = 427;
const OPEN_TREE: u32 = 428;
const MOVE_MOUNT: u32 = 429;
const FSOPEN: u32 = 430;
const FSCONFIG: u32 = 431;
const FSMOUNT: u32 = 432;
const FSPICK: u32 = 433;
const CLONE3: u32 = 435;
const MOUNT_SETATTR: u32 = 442;
const OPEN_TREE_ATTR: u32 = 467;

/// Where a comparison goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum To {
    Next,
    /// The check of a number with the bit of x32.
    X32,
    /// The checks of an `ioctl`.
    Ioctl,
    /// The checks of a `socket`.
    Socket,
    Allow,
    /// `EPERM`.
    Refuse,
    /// `ENOSYS`.
    Unknown,
    Kill,
}

/// An instruction before its jumps are distances.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// What follows is where this is jumped to.
    Here(To),
    Load(u32),
    Jump(u16, u32, To, To),
    Return(u32),
}

/// The filter of a confined process on `machine`.
fn program(machine: &Machine) -> Vec<Insn> {
    use Step::{Here, Jump, Load, Return};
    let mut steps = vec![
        Load(ARCHITECTURE),
        Jump(EQUAL, machine.audit, To::Next, To::Kill),
        Load(NUMBER),
    ];
    if machine.has_x32 {
        steps.push(Jump(AT_LEAST, X32, To::X32, To::Next));
    }
    steps.push(Jump(EQUAL, CLONE3, To::Unknown, To::Next));
    let refused = [
        machine.mount,
        machine.umount2,
        machine.pivot_root,
        OPEN_TREE,
        MOVE_MOUNT,
        FSOPEN,
        FSCONFIG,
        FSMOUNT,
        FSPICK,
        MOUNT_SETATTR,
        OPEN_TREE_ATTR,
        IO_URING_SETUP,
        IO_URING_ENTER,
        IO_URING_REGISTER,
    ];
    steps.extend(refused.map(|call| Jump(EQUAL, call, To::Refuse, To::Next)));
    steps.extend([
        Jump(EQUAL, machine.ioctl, To::Ioctl, To::Next),
        Jump(EQUAL, machine.socket, To::Socket, To::Allow),
        // A tracer that skips a call of its tracee gives it the number -1, which is no call.
        Here(To::X32),
        Jump(EQUAL, u32::MAX, To::Allow, To::Kill),
        Here(To::Ioctl),
        Load(argument(1)),
        Jump(EQUAL, TIOCSTI, To::Refuse, To::Next),
        Jump(EQUAL, TIOCLINUX, To::Refuse, To::Allow),
        Here(To::Socket),
        Load(argument(0)),
        Jump(EQUAL, AF_VSOCK, To::Refuse, To::Next),
        Jump(EQUAL, AF_NETLINK, To::Next, To::Allow),
        Load(argument(2)),
        Jump(EQUAL, NETLINK_ROUTE, To::Allow, To::Refuse),
        Here(To::Allow),
        Return(ALLOW),
        Here(To::Refuse),
        Return(ERRNO | libc::EPERM.unsigned_abs()),
        Here(To::Unknown),
        // Linux's `ENOSYS`, which another system's library numbers otherwise.
        Return(ERRNO | 38),
        Here(To::Kill),
        Return(KILL),
    ]);
    placed(&steps)
}

/// `steps` with each jump as its distance. Each goes forward, and the whole is far shorter than a
/// jump reaches.
fn placed(steps: &[Step]) -> Vec<Insn> {
    let mut places = Vec::new();
    let mut at = 0usize;
    for step in steps {
        match step {
            Step::Here(to) => places.push((*to, at)),
            _ => at += 1,
        }
    }
    let mut program = Vec::with_capacity(at);
    for step in steps {
        let next = program.len() + 1;
        let distance = |to: To| {
            let place = places.iter().find(|(held, _)| *held == to);
            let place = place.map_or(next, |(_, place)| *place);
            u8::try_from(place.saturating_sub(next)).unwrap_or(u8::MAX)
        };
        let (code, jt, jf, k) = match *step {
            Step::Here(_) => continue,
            Step::Load(from) => (LOAD, 0, 0, from),
            Step::Jump(code, k, yes, no) => (code, distance(yes), distance(no), k),
            Step::Return(verdict) => (RETURN, 0, 0, verdict),
        };
        program.push(Insn { code, jt, jf, k });
    }
    program
}

/// The filter, made once: a child reads it from the memory that it shares with the agent.
static FILTER: LazyLock<Vec<Insn>> = LazyLock::new(|| program(&HERE));

/// The filter of every confined process.
pub(crate) fn filter() -> &'static [Insn] {
    &FILTER
}

/// What a child gives up before its program runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Confine {
    /// Nothing: it holds what its user holds.
    Free,
    /// Any way to gain a privilege by what it runs.
    NoNewPrivileges,
    /// That, each capability and the calls that `filter` refuses.
    Hardened {
        filter: &'static [Insn],
        /// Whether the child may empty its bounding set: it is root until it takes its IDs.
        privileged: bool,
    },
}

/// The filter as bytes, as bubblewrap reads one.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn filter_bytes() -> Vec<u8> {
    let bytes = |insn: &Insn| {
        let [c0, c1] = insn.code.to_ne_bytes();
        let [k0, k1, k2, k3] = insn.k.to_ne_bytes();
        [c0, c1, insn.jt, insn.jf, k0, k1, k2, k3]
    };
    filter().iter().flat_map(bytes).collect()
}

/// The calls of a child between its `clone` and its program: none allocates or takes a lock.
#[cfg(target_os = "linux")]
mod linux {
    use std::io::{Error, Result};

    use rustix::thread::{CapabilitySet, CapabilitySets};

    use super::{Confine, Insn};

    impl Confine {
        /// What comes before the child takes its IDs.
        pub(crate) fn before_ids(&self) -> Result<()> {
            match self {
                // An agent that is not root could not change the set, and its child has nothing
                // that the set would let it gain.
                Confine::Hardened {
                    privileged: true, ..
                } => drop_bounding_set(),
                _ => Ok(()),
            }
        }

        /// What comes after it. The filter is the last, so that it refuses none of these.
        pub(crate) fn after_ids(&self) -> Result<()> {
            match self {
                Confine::Free => Ok(()),
                Confine::NoNewPrivileges => Ok(rustix::thread::set_no_new_privs(true)?),
                Confine::Hardened { filter, .. } => {
                    hold_no_capability()?;
                    rustix::thread::set_no_new_privs(true)?;
                    install(filter)
                }
            }
        }
    }

    /// Empties the bounding set, so that no program the process runs gives it a capability. It takes
    /// a capability itself, and comes before the process changes its IDs.
    #[allow(unsafe_code)]
    fn drop_bounding_set() -> Result<()> {
        // A set holds 64 at most; the kernel refuses the first number that it does not know.
        for capability in 0..64u64 {
            // SAFETY: the call takes numbers alone and changes only the calling thread, which is
            // the whole process.
            let dropped = unsafe { libc::prctl(libc::PR_CAPBSET_DROP, capability, 0, 0, 0) };
            if dropped != 0 {
                let error = Error::last_os_error();
                return match error.raw_os_error() {
                    Some(libc::EINVAL) if capability > 0 => Ok(()),
                    _ => Err(error),
                };
            }
        }
        Ok(())
    }

    /// Clears the ambient, inheritable, permitted and effective sets.
    fn hold_no_capability() -> Result<()> {
        rustix::thread::clear_ambient_capability_set()?;
        let none = CapabilitySet::empty();
        rustix::thread::set_capabilities(
            None,
            CapabilitySets {
                effective: none,
                permitted: none,
                inheritable: none,
            },
        )?;
        Ok(())
    }

    /// Puts the calling thread under `program` for good. It can gain no privilege by what it runs
    /// already, without which the kernel takes a filter only from a capability's holder.
    #[allow(unsafe_code)]
    fn install(program: &[Insn]) -> Result<()> {
        let len =
            u16::try_from(program.len()).map_err(|_| Error::from_raw_os_error(libc::E2BIG))?;
        let whole = libc::sock_fprog {
            len,
            filter: program.as_ptr().cast_mut().cast(),
        };
        // SAFETY: `Insn` has the layout of `sock_filter`, the kernel reads `len` of them and writes
        // nothing, and it copies them before it answers.
        let installed = unsafe {
            libc::syscall(
                libc::SYS_seccomp,
                libc::SECCOMP_SET_MODE_FILTER,
                0,
                &raw const whole,
            )
        };
        if installed == 0 {
            Ok(())
        } else {
            Err(Error::last_os_error())
        }
    }
}

#[cfg(test)]
#[path = "confine.test.rs"]
mod tests;
