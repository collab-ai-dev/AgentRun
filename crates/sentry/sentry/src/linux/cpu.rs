//! The CPU's own state the platform touches: the GS base, which the page enter loads for the
//! application and no code of the sentry uses, the feature mask of `XCR0`, and the CPU the
//! calling thread runs on.

/// Whether an address is canonical in a 48-bit address space.
#[inline(always)]
pub const fn canonical(addr: u64) -> bool {
    let top = addr >> 47;
    top == 0 || top == 0x1_ffff
}

/// The GS base, as `RDGSBASE` reads it.
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
#[inline(always)]
pub fn gs_base() -> u64 {
    let v: u64;
    // SAFETY: `RDGSBASE` reads a register into `v` and touches no memory; the guest kernel enables
    // the instruction for user space.
    unsafe {
        core::arch::asm!("rdgsbase {}", out(reg) v, options(nomem, nostack, preserves_flags));
    }
    v
}

/// Makes `v` the GS base: `true` when `RDGSBASE` already reads it, `false` with nothing written
/// for a base that is not canonical (on which `WRGSBASE` would fault), else writes it and
/// answers `true`. The base the CPU holds is always canonical, so the common case of an
/// unchanged base checks nothing more.
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
#[inline(always)]
pub fn set_gs_base(v: u64) -> bool {
    if gs_base() == v {
        return true;
    }
    if !canonical(v) {
        return false;
    }
    // SAFETY: `WRGSBASE` writes a register with a canonical value; no code of the sentry, its C
    // library or its allocator uses the GS base, so nothing the sentry runs reads through it.
    unsafe {
        core::arch::asm!("wrgsbase {}", in(reg) v, options(nomem, nostack, preserves_flags));
    }
    true
}

/// `XCR0`: the feature mask a signal frame's software area names.
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
pub fn xcr0() -> u64 {
    let (lo, hi): (u32, u32);
    // SAFETY: `XGETBV` with `ECX` 0 reads `XCR0` into `EDX:EAX` and touches no memory; every CPU
    // the switcher runs on has `XSAVE`.
    unsafe {
        core::arch::asm!("xgetbv", in("ecx") 0, out("eax") lo, out("edx") hi, options(nomem, nostack, preserves_flags));
    }
    (u64::from(hi) << 32) | u64::from(lo)
}

/// Whether the CPU has `RDTSCP`: `CPUID` leaf 0x8000_0001, `EDX` bit 27, asked once.
#[cfg(target_arch = "x86_64")]
fn has_rdtscp() -> bool {
    static HAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HAS.get_or_init(|| {
        let top = core::arch::x86_64::__cpuid(0x8000_0000).eax;
        top >= 0x8000_0001 && core::arch::x86_64::__cpuid(0x8000_0001).edx & (1 << 27) != 0
    })
}

/// The CPU the calling thread runs on, as the guest kernel numbers it: the low 12 bits of
/// `RDTSCP`'s auxiliary word. `None` where the CPU has no `RDTSCP`.
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
pub fn current_cpu() -> Option<u32> {
    if !has_rdtscp() {
        return None;
    }
    let mut aux = 0u32;
    // SAFETY: `RDTSCP` is present (checked above); it writes the time stamp to `EDX:EAX`, which
    // the intrinsic returns, and the auxiliary word to `aux`, a local of this frame.
    unsafe {
        core::arch::x86_64::__rdtscp(&mut aux);
    }
    Some(aux & 0xfff)
}

/// The switcher exists on x86_64 only.
#[cfg(not(target_arch = "x86_64"))]
pub fn gs_base() -> u64 {
    0
}

/// The switcher exists on x86_64 only: a canonical base is taken, as the enter there would.
#[cfg(not(target_arch = "x86_64"))]
pub fn set_gs_base(v: u64) -> bool {
    canonical(v)
}

/// The switcher exists on x86_64 only.
#[cfg(not(target_arch = "x86_64"))]
pub fn xcr0() -> u64 {
    0
}

/// No CPU number is read off x86_64.
#[cfg(not(target_arch = "x86_64"))]
pub fn current_cpu() -> Option<u32> {
    None
}

#[cfg(test)]
#[path = "cpu.test.rs"]
mod tests;
