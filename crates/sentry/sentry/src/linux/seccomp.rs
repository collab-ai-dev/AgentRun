//! The install of a seccomp program: `PR_SET_NO_NEW_PRIVS`, then `seccomp(SET_MODE_FILTER)`,
//! with `SECCOMP_FILTER_FLAG_TSYNC` for the sentry's own filter.

use agentrun_sentry_kernel::platform::{Errno, SysResult};

use super::sys::{self, args, call};
use crate::filter::bpf::{Insn, to_bytes};

/// `SECCOMP_FILTER_FLAG_TSYNC`.
pub const TSYNC: u64 = 1;

/// Installs `program`; with `TSYNC` a nonzero answer (a thread that could not sync) is refused.
#[allow(unsafe_code)]
pub fn install(program: &[Insn], flags: u64) -> SysResult<()> {
    sys::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0)?;
    let bytes = to_bytes(program);
    let len = u16::try_from(program.len()).map_err(|_| Errno::EINVAL)?;
    let prog = libc::sock_fprog {
        len,
        filter: bytes.as_ptr() as *mut libc::sock_filter,
    };
    // SAFETY: the program's bytes and the `sock_fprog` that points to them are borrowed for the
    // call; the kernel copies the program before it answers.
    let r = unsafe {
        call(
            libc::SYS_seccomp,
            args(&[1, flags, &prog as *const libc::sock_fprog as u64]),
        )
    }?;
    if r != 0 {
        return Err(Errno::EAGAIN);
    }
    Ok(())
}
