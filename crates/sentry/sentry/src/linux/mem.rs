//! The sentry's own copy routines, `sentry_memcpy` and `sentry_memmove`, SSE2 only. A short copy
//! takes at most four loads and four stores, all made before any store, with none of the start-up
//! of a string instruction; a long one holds its tail (or head) in registers and moves 64 bytes a
//! step. In the static musl build `memcpy` and `memmove` are these routines, so the sentry's code,
//! its allocator and the C library all copy with them.
//!
//! The length classes of `sentry_memcpy`:
//!
//! - 0: nothing;
//! - 1 to 3: the first byte and the last two (a word at `n - 2`), both loaded before any store;
//! - 4 to 7 and 8 to 16: two overlapping moves of 4 and of 8 bytes;
//! - 17 to 32: two overlapping 16-byte moves;
//! - 33 to 64: four overlapping 16-byte moves (`[0]`, `[16]`, `[n - 32]`, `[n - 16]`);
//! - 65 to 512: the last 64 bytes held in `xmm4` to `xmm7` first, 64 bytes a step while more
//!   than 64 remain, then the held tail stored;
//! - above 512: the last 8 bytes held, `rep movsq` of `n / 8` words, the held tail stored.
//!
//! The bounds are tested smallest first (16, then 32, 64 and 512), so the short copies most calls
//! make take the fewest compares.
//!
//! `sentry_memmove` copies forward (as `sentry_memcpy`) when the destination does not start inside
//! the source (`dst - src`, unsigned, is at least `n`) and when `n` is at most 64, since every class
//! up to 64 bytes loads all its bytes before it stores. Otherwise it holds the first 64 source
//! bytes, copies 64 bytes a step from the end down while more than 64 remain, then stores the held
//! head.

core::arch::global_asm!(
    ".text",
    ".globl sentry_memcpy",
    ".type sentry_memcpy, @function",
    ".p2align 4",
    "sentry_memcpy:",
    "    mov rax, rdi",
    "    cmp rdx, 16",
    "    ja .Lsentry_mc_17_up",
    "    cmp rdx, 8",
    "    jae .Lsentry_mc_8_16",
    "    cmp rdx, 4",
    "    jae .Lsentry_mc_4_7",
    "    test rdx, rdx",
    "    jz .Lsentry_mc_done",
    "    movzx ecx, byte ptr [rsi]",
    "    cmp rdx, 1",
    "    je .Lsentry_mc_one",
    "    movzx r8d, word ptr [rsi + rdx - 2]",
    "    mov byte ptr [rdi], cl",
    "    mov word ptr [rdi + rdx - 2], r8w",
    "    ret",
    ".Lsentry_mc_one:",
    "    mov byte ptr [rdi], cl",
    ".Lsentry_mc_done:",
    "    ret",
    ".Lsentry_mc_4_7:",
    "    mov ecx, dword ptr [rsi]",
    "    mov r8d, dword ptr [rsi + rdx - 4]",
    "    mov dword ptr [rdi], ecx",
    "    mov dword ptr [rdi + rdx - 4], r8d",
    "    ret",
    ".Lsentry_mc_8_16:",
    "    mov rcx, qword ptr [rsi]",
    "    mov r8, qword ptr [rsi + rdx - 8]",
    "    mov qword ptr [rdi], rcx",
    "    mov qword ptr [rdi + rdx - 8], r8",
    "    ret",
    ".Lsentry_mc_17_up:",
    "    cmp rdx, 32",
    "    ja .Lsentry_mc_33_up",
    "    movdqu xmm0, xmmword ptr [rsi]",
    "    movdqu xmm1, xmmword ptr [rsi + rdx - 16]",
    "    movdqu xmmword ptr [rdi], xmm0",
    "    movdqu xmmword ptr [rdi + rdx - 16], xmm1",
    "    ret",
    ".Lsentry_mc_33_up:",
    "    cmp rdx, 64",
    "    ja .Lsentry_mc_long",
    "    movdqu xmm0, xmmword ptr [rsi]",
    "    movdqu xmm1, xmmword ptr [rsi + 16]",
    "    movdqu xmm2, xmmword ptr [rsi + rdx - 32]",
    "    movdqu xmm3, xmmword ptr [rsi + rdx - 16]",
    "    movdqu xmmword ptr [rdi], xmm0",
    "    movdqu xmmword ptr [rdi + 16], xmm1",
    "    movdqu xmmword ptr [rdi + rdx - 32], xmm2",
    "    movdqu xmmword ptr [rdi + rdx - 16], xmm3",
    "    ret",
    ".Lsentry_mc_long:",
    "    cmp rdx, 512",
    "    ja .Lsentry_mc_words",
    "    movdqu xmm4, xmmword ptr [rsi + rdx - 64]",
    "    movdqu xmm5, xmmword ptr [rsi + rdx - 48]",
    "    movdqu xmm6, xmmword ptr [rsi + rdx - 32]",
    "    movdqu xmm7, xmmword ptr [rsi + rdx - 16]",
    "    lea r9, [rdi + rdx - 64]",
    "    mov rcx, rdx",
    "    mov r8, rdi",
    ".Lsentry_mc_step:",
    "    movdqu xmm0, xmmword ptr [rsi]",
    "    movdqu xmm1, xmmword ptr [rsi + 16]",
    "    movdqu xmm2, xmmword ptr [rsi + 32]",
    "    movdqu xmm3, xmmword ptr [rsi + 48]",
    "    movdqu xmmword ptr [r8], xmm0",
    "    movdqu xmmword ptr [r8 + 16], xmm1",
    "    movdqu xmmword ptr [r8 + 32], xmm2",
    "    movdqu xmmword ptr [r8 + 48], xmm3",
    "    add rsi, 64",
    "    add r8, 64",
    "    sub rcx, 64",
    "    cmp rcx, 64",
    "    ja .Lsentry_mc_step",
    "    movdqu xmmword ptr [r9], xmm4",
    "    movdqu xmmword ptr [r9 + 16], xmm5",
    "    movdqu xmmword ptr [r9 + 32], xmm6",
    "    movdqu xmmword ptr [r9 + 48], xmm7",
    "    ret",
    ".Lsentry_mc_words:",
    "    mov r8, qword ptr [rsi + rdx - 8]",
    "    mov rcx, rdx",
    "    shr rcx, 3",
    "    rep movsq",
    "    mov qword ptr [rax + rdx - 8], r8",
    "    ret",
    ".size sentry_memcpy, . - sentry_memcpy",
    "",
    ".globl sentry_memmove",
    ".type sentry_memmove, @function",
    ".p2align 4",
    "sentry_memmove:",
    "    mov rax, rdi",
    "    sub rax, rsi",
    "    cmp rax, rdx",
    "    jae sentry_memcpy",
    "    cmp rdx, 64",
    "    jbe sentry_memcpy",
    "    mov rax, rdi",
    "    movdqu xmm4, xmmword ptr [rsi]",
    "    movdqu xmm5, xmmword ptr [rsi + 16]",
    "    movdqu xmm6, xmmword ptr [rsi + 32]",
    "    movdqu xmm7, xmmword ptr [rsi + 48]",
    "    mov rcx, rdx",
    ".Lsentry_mm_step:",
    "    sub rcx, 64",
    "    movdqu xmm0, xmmword ptr [rsi + rcx]",
    "    movdqu xmm1, xmmword ptr [rsi + rcx + 16]",
    "    movdqu xmm2, xmmword ptr [rsi + rcx + 32]",
    "    movdqu xmm3, xmmword ptr [rsi + rcx + 48]",
    "    movdqu xmmword ptr [rdi + rcx], xmm0",
    "    movdqu xmmword ptr [rdi + rcx + 16], xmm1",
    "    movdqu xmmword ptr [rdi + rcx + 32], xmm2",
    "    movdqu xmmword ptr [rdi + rcx + 48], xmm3",
    "    cmp rcx, 64",
    "    ja .Lsentry_mm_step",
    "    movdqu xmmword ptr [rdi], xmm4",
    "    movdqu xmmword ptr [rdi + 16], xmm5",
    "    movdqu xmmword ptr [rdi + 32], xmm6",
    "    movdqu xmmword ptr [rdi + 48], xmm7",
    "    ret",
    ".size sentry_memmove, . - sentry_memmove",
);

// In the static musl build the C library's two routines are these: the link resolves every
// `memcpy` and `memmove` of the binary to them and leaves musl's objects out.
#[cfg(target_env = "musl")]
core::arch::global_asm!(
    ".globl memcpy",
    ".type memcpy, @function",
    ".set memcpy, sentry_memcpy",
    ".globl memmove",
    ".type memmove, @function",
    ".set memmove, sentry_memmove",
);

#[cfg(test)]
#[path = "mem.test.rs"]
mod tests;
