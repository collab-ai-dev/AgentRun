//! The program's stack image: from the top down, the executable's name, `"x86_64"`, the
//! environment and argument strings (last first), 16-byte alignment, the 16 random bytes, then
//! `argc`, `argv`, `envp` and the auxiliary vector at a 16-aligned stack pointer.

use crate::platform::{Errno, SysResult};

pub const AT_NULL: u64 = 0;
pub const AT_PHDR: u64 = 3;
pub const AT_PHENT: u64 = 4;
pub const AT_PHNUM: u64 = 5;
pub const AT_PAGESZ: u64 = 6;
pub const AT_BASE: u64 = 7;
pub const AT_FLAGS: u64 = 8;
pub const AT_ENTRY: u64 = 9;
pub const AT_UID: u64 = 11;
pub const AT_EUID: u64 = 12;
pub const AT_GID: u64 = 13;
pub const AT_EGID: u64 = 14;
pub const AT_PLATFORM: u64 = 15;
pub const AT_HWCAP: u64 = 16;
pub const AT_CLKTCK: u64 = 17;
pub const AT_SECURE: u64 = 23;
pub const AT_RANDOM: u64 = 25;
pub const AT_HWCAP2: u64 = 26;
pub const AT_EXECFN: u64 = 31;
pub const AT_SYSINFO_EHDR: u64 = 33;
pub const AT_MINSIGSTKSZ: u64 = 51;

/// `AT_HWCAP`.
pub const HWCAP: u64 = 0x178b_fbff;
/// The platform string.
pub const PLATFORM: &[u8] = b"x86_64\0";

/// The values of the auxiliary vector that the loader and the credentials give.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AuxInputs {
    pub phdr: u64,
    pub phnum: u64,
    /// The interpreter's base, or 0.
    pub base: u64,
    pub entry: u64,
    pub uid: u32,
    pub euid: u32,
    pub gid: u32,
    pub egid: u32,
    pub secure: bool,
    /// The vDSO's address, 0 for none.
    pub vdso: u64,
    /// The guest kernel's `AT_MINSIGSTKSZ`, 0 for none.
    pub minsigstksz: u64,
}

/// A built stack image.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StackImage {
    /// The bytes of `[sp, top)`.
    pub bytes: Vec<u8>,
    pub sp: u64,
    pub args: (u64, u64),
    pub env: (u64, u64),
    /// The vector, to its null entry.
    pub auxv: Vec<(u64, u64)>,
}

/// Builds the image below `top`; a stack pointer below `floor` answers `E2BIG`.
pub fn build(
    top: u64,
    floor: u64,
    argv: &[Vec<u8>],
    envp: &[Vec<u8>],
    execfn: &[u8],
    random: &[u8; 16],
    aux: &AuxInputs,
) -> SysResult<StackImage> {
    let down = |p: u64, n: usize| p.checked_sub(n as u64).ok_or(Errno::E2BIG);
    let mut p = top;
    p = down(p, execfn.len() + 1)?;
    let execfn_at = p;
    p = down(p, PLATFORM.len())?;
    let platform_at = p;
    let env_end = p;
    let mut env_at = vec![0u64; envp.len()];
    for (i, e) in envp.iter().enumerate().rev() {
        p = down(p, e.len() + 1)?;
        env_at[i] = p;
    }
    let env_start = p;
    let mut arg_at = vec![0u64; argv.len()];
    for (i, a) in argv.iter().enumerate().rev() {
        p = down(p, a.len() + 1)?;
        arg_at[i] = p;
    }
    let arg_start = p;
    p &= !15;
    p = down(p, 16)?;
    let random_at = p;
    let mut auxv = vec![
        (AT_PHDR, aux.phdr),
        (AT_PHENT, 56),
        (AT_PHNUM, aux.phnum),
        (AT_PAGESZ, 4096),
        (AT_BASE, aux.base),
        (AT_FLAGS, 0),
        (AT_ENTRY, aux.entry),
        (AT_UID, u64::from(aux.uid)),
        (AT_EUID, u64::from(aux.euid)),
        (AT_GID, u64::from(aux.gid)),
        (AT_EGID, u64::from(aux.egid)),
        (AT_SECURE, u64::from(aux.secure)),
        (AT_CLKTCK, 100),
        (AT_RANDOM, random_at),
        (AT_PLATFORM, platform_at),
        (AT_HWCAP, HWCAP),
        (AT_HWCAP2, 2),
        (AT_EXECFN, execfn_at),
    ];
    if aux.vdso != 0 {
        auxv.push((AT_SYSINFO_EHDR, aux.vdso));
    }
    if aux.minsigstksz != 0 {
        auxv.push((AT_MINSIGSTKSZ, aux.minsigstksz));
    }
    auxv.push((AT_NULL, 0));
    let words = 1 + argv.len() + 1 + envp.len() + 1 + 2 * auxv.len();
    let sp = down(p, words * 8)? & !15;
    if sp < floor {
        return Err(Errno::E2BIG);
    }
    let mut bytes = vec![0u8; (top - sp) as usize];
    let mut put = |at: u64, b: &[u8]| {
        let o = (at - sp) as usize;
        bytes[o..o + b.len()].copy_from_slice(b);
    };
    put(execfn_at, execfn);
    put(platform_at, PLATFORM);
    for (a, s) in env_at.iter().zip(envp) {
        put(*a, s);
    }
    for (a, s) in arg_at.iter().zip(argv) {
        put(*a, s);
    }
    put(random_at, random);
    let mut at = sp;
    let mut word = |v: u64| {
        put(at, &v.to_le_bytes());
        at += 8;
    };
    word(argv.len() as u64);
    for a in &arg_at {
        word(*a);
    }
    word(0);
    for e in &env_at {
        word(*e);
    }
    word(0);
    for &(k, v) in &auxv {
        word(k);
        word(v);
    }
    Ok(StackImage {
        bytes,
        sp,
        args: (arg_start, env_start),
        env: (env_start, env_end),
        auxv,
    })
}
