//! The CPU's own state the platform touches: the GS base, which the page enter loads for the
//! application and no code of the sentry uses, and the feature mask of `XCR0`.

/// The GS base, as `RDGSBASE` reads it.
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
pub fn gs_base() -> u64 {
    let v: u64;
    // SAFETY: `RDGSBASE` reads a register into `v` and touches no memory; the guest kernel enables
    // the instruction for user space.
    unsafe {
        core::arch::asm!("rdgsbase {}", out(reg) v, options(nomem, nostack, preserves_flags));
    }
    v
}

/// Writes the GS base with `WRGSBASE` unless `RDGSBASE` already reads it.
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
pub fn set_gs_base(v: u64) {
    if gs_base() == v {
        return;
    }
    // SAFETY: `WRGSBASE` writes a register; no code of the sentry, its C library or its
    // allocator uses the GS base, so nothing the sentry runs reads through it.
    unsafe {
        core::arch::asm!("wrgsbase {}", in(reg) v, options(nomem, nostack, preserves_flags));
    }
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

/// The switcher exists on x86_64 only.
#[cfg(not(target_arch = "x86_64"))]
pub fn gs_base() -> u64 {
    0
}

/// The switcher exists on x86_64 only.
#[cfg(not(target_arch = "x86_64"))]
pub fn set_gs_base(_v: u64) {}

/// The switcher exists on x86_64 only.
#[cfg(not(target_arch = "x86_64"))]
pub fn xcr0() -> u64 {
    0
}
