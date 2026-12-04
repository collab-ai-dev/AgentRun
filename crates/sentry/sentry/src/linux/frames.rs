//! The sentry's own image as loaded (its base, its build ID, its code and its unwind tables),
//! read once from its program headers, and the frames of its panic record: an `.eh_frame` walk
//! from the panic hook's own registers over a copy of the thread's stack, or the return
//! addresses a scan of that copy finds where the walk says too little.

use std::sync::OnceLock;

use agentrun_sentry_control::elf::{
    self, Image, PF_W, PF_X, PHDR_SIZE, PT_GNU_EH_FRAME, PT_LOAD, PT_NOTE, PT_PHDR, Segment,
};
use agentrun_sentry_control::scan::{self, Code};
use agentrun_sentry_control::unwind::{Regs, Stack, Tables};

use super::sys;

/// Return addresses a panic record carries at most.
pub const PANIC_FRAMES: usize = 40;
/// The bytes of the stack the walk copies at most.
const STACK_COPY: usize = 64 * 1024;
/// The bound of a record's `frames` field.
const FRAMES_FIELD: usize = 512;

/// The sentry's image as loaded.
#[derive(Debug)]
pub struct OwnImage {
    /// The address of its first mapping (file offset 0).
    pub base: u64,
    /// Its GNU build ID, lower-case hexadecimal; empty where it has none.
    pub build_id: String,
    code: Code<'static>,
    tables: Option<Tables<'static>>,
}

static IMAGE: OnceLock<Option<OwnImage>> = OnceLock::new();

/// The sentry's image, read on the first call.
pub fn image() -> Option<&'static OwnImage> {
    IMAGE.get_or_init(read_image).as_ref()
}

#[allow(unsafe_code)]
fn read_image() -> Option<OwnImage> {
    // SAFETY: `getauxval` reads the auxiliary vector the kernel gave the process; no memory of
    // the caller is touched.
    let (phdr, phnum) = unsafe {
        (
            libc::getauxval(libc::AT_PHDR),
            libc::getauxval(libc::AT_PHNUM),
        )
    };
    let count = usize::try_from(phnum).ok()?;
    if phdr == 0 || count == 0 {
        return None;
    }
    // SAFETY: `AT_PHDR` names the program's `AT_PHNUM` program headers, loaded with the program
    // and never unmapped or written while it runs.
    let table: &'static [u8] =
        unsafe { std::slice::from_raw_parts(phdr as *const u8, count * PHDR_SIZE) };
    let headers = elf::parse_program_headers(table, count);
    // A position-independent program's load bias; a fixed one has none.
    let bias = headers
        .iter()
        .find(|h| h.kind == PT_PHDR)
        .map_or(0, |h| phdr.wrapping_sub(h.vaddr));
    let segments = headers
        .iter()
        .filter(|h| h.kind == PT_LOAD && h.flags & PF_W == 0)
        .filter_map(|h| {
            let len = usize::try_from(h.filesz).ok()?;
            let at = bias.wrapping_add(h.vaddr) as *const u8;
            // SAFETY: a loaded segment that is not writable stays mapped and unchanged for the
            // process's life, and its first `filesz` bytes are the file's.
            let bytes: &'static [u8] = unsafe { std::slice::from_raw_parts(at, len) };
            Some(Segment {
                vaddr: h.vaddr,
                bytes,
            })
        })
        .collect();
    let image = Image::new(segments);
    let build_id = headers
        .iter()
        .filter(|h| h.kind == PT_NOTE)
        .find_map(|h| {
            elf::build_id_from_notes(image.bytes(h.vaddr, usize::try_from(h.filesz).ok()?)?)
        })
        .map(elf::hex)
        .unwrap_or_default();
    let ranges = headers
        .iter()
        .filter(|h| h.kind == PT_LOAD && h.flags & PF_X != 0)
        .map(|h| {
            let start = bias.wrapping_add(h.vaddr);
            (start, start.wrapping_add(h.memsz))
        })
        .collect();
    let tables = headers
        .iter()
        .find(|h| h.kind == PT_GNU_EH_FRAME)
        .and_then(|h| Tables::new(image.clone(), h.vaddr));
    Some(OwnImage {
        base: bias.wrapping_add(elf::first_load(&headers)),
        build_id,
        code: Code::new(image, bias, ranges),
        tables,
    })
}

/// The end of the calling thread's stack, from the C library.
#[allow(unsafe_code)]
fn stack_end() -> Option<u64> {
    // SAFETY: an all-zero attribute object is a valid argument; `pthread_getattr_np` fills it
    // before it is read, and it is destroyed once read. The two outputs are locals.
    unsafe {
        let mut attr: libc::pthread_attr_t = std::mem::zeroed();
        if libc::pthread_getattr_np(libc::pthread_self(), &mut attr) != 0 {
            return None;
        }
        let mut addr: *mut libc::c_void = std::ptr::null_mut();
        let mut size: libc::size_t = 0;
        let r = libc::pthread_attr_getstack(&attr, &mut addr, &mut size);
        libc::pthread_attr_destroy(&mut attr);
        (r == 0).then(|| (addr as u64).wrapping_add(size as u64))
    }
}

/// The calling thread's return addresses as offsets of the image, joined by `,` within 512
/// bytes, for a panic record: an `.eh_frame` walk from this function's own registers (at most
/// 40 frames), or the scanned words where the walk finds fewer than 3, up to the first address
/// past the image's code. The first thread gets
/// none: the C library finds its stack bounds by calls that the filter refuses.
#[allow(unsafe_code)]
#[inline(never)]
pub fn panic_frames() -> String {
    let Some(image) = image() else {
        return String::new();
    };
    if sys::gettid() == super::start::pid() {
        return String::new();
    }
    let (pc, sp, bp): (u64, u64, u64);
    // SAFETY: reads the instruction pointer, the stack pointer and `rbp` into three registers;
    // no memory is touched.
    unsafe {
        core::arch::asm!(
            "lea {pc}, [rip]",
            "mov {sp}, rsp",
            "mov {bp}, rbp",
            pc = out(reg) pc,
            sp = out(reg) sp,
            bp = out(reg) bp,
            options(nomem, nostack, preserves_flags),
        );
    }
    let Some(end) = stack_end().filter(|&e| e > sp) else {
        return String::new();
    };
    let len = usize::try_from(end - sp).map_or(STACK_COPY, |n| n.min(STACK_COPY));
    let mut bytes = vec![0u8; len];
    // SAFETY: `[sp, sp + len)` lies within this thread's own stack, between its stack pointer
    // and the end the C library gives, so it is mapped and readable; it is copied as plain bytes
    // and no value is read from it in place.
    unsafe { std::ptr::copy_nonoverlapping(sp as *const u8, bytes.as_mut_ptr(), len) };
    let stack = Stack { start: sp, bytes };
    let regs = Regs {
        pc,
        sp,
        bp: Some(bp),
    };
    let chain = scan::chain(
        image.tables.as_ref(),
        &image.code,
        &stack,
        Some(regs),
        PANIC_FRAMES,
        PANIC_FRAMES,
    );
    // An address past the image (a shared library's) has no offset in it.
    let inside: Vec<u64> = chain
        .best()
        .iter()
        .copied()
        .take_while(|&f| image.code.holds(f))
        .collect();
    scan::offsets_field(&inside, image.base, FRAMES_FIELD)
}

#[cfg(test)]
#[path = "frames.test.rs"]
mod tests;
