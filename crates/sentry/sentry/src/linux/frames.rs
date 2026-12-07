//! The sentry's own image as loaded (its base, its build ID, its code and its unwind tables),
//! read once from its program headers; each thread's stack bounds, recorded as it starts; and
//! the frames of its panic and fault records: an `.eh_frame` walk from the thread's registers
//! (the panic hook's own, or those the fault interrupted) over its stack, or the return
//! addresses a scan of the stack finds where the walk says too little.

use std::cell::Cell;
use std::sync::OnceLock;

use agentrun_sentry_control::elf::{
    self, Image, PF_W, PF_X, PHDR_SIZE, PT_GNU_EH_FRAME, PT_LOAD, PT_NOTE, PT_PHDR, Segment,
};
use agentrun_sentry_control::scan::{self, Code};
use agentrun_sentry_control::unwind::{Regs, Stack, StackView, Tables};

use super::sys;

/// Return addresses a panic record carries at most; frames a fault record carries at most.
pub const PANIC_FRAMES: usize = 40;
/// The bytes of the stack the walk reads at most.
const STACK_COPY: usize = 64 * 1024;
/// The bound of a record's `frames` field.
pub const FRAMES_FIELD: usize = 512;

thread_local! {
    /// The thread's stack as `(low, high)`, recorded at its start; `(0, 0)` where none was. A
    /// constant of a type with no destructor in the program's own static TLS: a read is a load
    /// relative to the thread pointer, with no call, which a signal handler may make.
    static STACK: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

/// Records the calling thread's stack bounds, from the C library, for its fault and panic
/// records. Each thread of the sentry records them as it starts; the first thread records its own
/// before the filter, which refuses the calls the C library finds them by.
pub fn record_stack() {
    if let Some(bounds) = stack_bounds() {
        STACK.set(bounds);
    }
}

/// The calling thread's recorded stack bounds, read with no call.
fn recorded_stack() -> Option<(u64, u64)> {
    let (low, high) = STACK.get();
    (low < high).then_some((low, high))
}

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
    // A position-independent program's load bias, from its `PT_PHDR`; a static one has none (its
    // linker writes one only beside an interpreter), and the C library, which relocated it, gives
    // its bias. A fixed program's is 0.
    let bias = match headers.iter().find(|h| h.kind == PT_PHDR) {
        Some(h) => phdr.wrapping_sub(h.vaddr),
        None => main_bias(phdr).unwrap_or(0),
    };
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

/// The load bias the C library gives the program whose program headers are at `phdr`: a call
/// that may lock, never made in a signal handler.
#[allow(unsafe_code)]
fn main_bias(phdr: u64) -> Option<u64> {
    unsafe extern "C" fn visit(
        info: *mut libc::dl_phdr_info,
        _size: usize,
        data: *mut libc::c_void,
    ) -> libc::c_int {
        // SAFETY: the C library passes an entry live for the call, and `data` is the caller's
        // `(u64, Option<u64>)`, borrowed mutably for the whole walk.
        let (info, found) = unsafe { (&*info, &mut *data.cast::<(u64, Option<u64>)>()) };
        if info.dlpi_phdr as u64 == found.0 {
            found.1 = Some(info.dlpi_addr);
            return 1;
        }
        0
    }
    let mut found: (u64, Option<u64>) = (phdr, None);
    // SAFETY: the callback reads each entry for its call alone and writes only `found`, which
    // outlives the walk.
    unsafe { libc::dl_iterate_phdr(Some(visit), (&raw mut found).cast::<libc::c_void>()) };
    found.1
}

/// The calling thread's stack as `(low, high)`, from the C library: a call that allocates and
/// may lock, never made in a signal handler.
#[allow(unsafe_code)]
fn stack_bounds() -> Option<(u64, u64)> {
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
        (r == 0).then(|| (addr as u64, (addr as u64).wrapping_add(size as u64)))
    }
}

/// The end of the calling thread's stack: the one it recorded at its start, else the C
/// library's. The first thread that recorded none gets none: the C library finds its stack
/// bounds by calls that the filter refuses.
fn stack_end() -> Option<u64> {
    if let Some((_, high)) = recorded_stack() {
        return Some(high);
    }
    if sys::gettid() == super::start::pid() {
        return None;
    }
    stack_bounds().map(|(_, high)| high)
}

/// The calling thread's return addresses as offsets of the image, joined by `,` within 512
/// bytes, for a panic record: an `.eh_frame` walk from this function's own registers (at most
/// 40 frames), or the scanned words where the walk finds fewer than 3, up to the first address
/// past the image's code. A thread with no stack end gets none.
#[allow(unsafe_code)]
#[inline(never)]
pub fn panic_frames() -> String {
    let Some(image) = image() else {
        return String::new();
    };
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
    // and the end the C library gives (at the thread's start or now), so it is mapped and
    // readable; it is copied as plain bytes and no value is read from it in place.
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

/// The frames of a fault record, as image offsets joined by `,` in `field` (answers the
/// field's length): the faulting instruction `pc`, then the return addresses an `.eh_frame` walk
/// finds from the interrupted registers, or the scanned words where the walk finds fewer than 3;
/// 40 in all, up to the first address past the image's code. The walk reads at most 64 KiB of the
/// thread's stack in place, from its stack pointer up, within the bounds the thread recorded at
/// its start. `None` where the thread recorded none or the image was never read.
///
/// The fault handler calls it: it allocates nothing, takes no lock and calls no function of the
/// C library.
#[allow(unsafe_code)]
pub fn fault_frames(pc: u64, sp: u64, bp: u64, field: &mut [u8; FRAMES_FIELD]) -> Option<usize> {
    // The start read the image; a first read here would allocate.
    let image = IMAGE.get()?.as_ref()?;
    let (low, high) = recorded_stack()?;
    // A stack pointer past the guard page (an overflow) reads from the stack's low end.
    let start = sp.clamp(low, high);
    let len = usize::try_from(high - start).map_or(STACK_COPY, |n| n.min(STACK_COPY));
    // SAFETY: `[start, start + len)` lies within this thread's own stack, between the stack
    // pointer the fault interrupted (or the stack's low end, where the pointer is below it) and
    // the end the thread recorded at its start, so it is mapped and readable. The handler runs on
    // a stack of its own (the last-words stack or the thread's alternate one), so the interrupted
    // frames there do not change while the slice lives.
    let bytes: &[u8] = unsafe { std::slice::from_raw_parts(start as *const u8, len) };
    let stack = StackView { start, bytes };
    let mut frames = [0u64; PANIC_FRAMES];
    // The faulting function first, where it is the image's; the walk then starts at index 1.
    frames[0] = pc;
    let first = usize::from(image.code.holds(pc));
    let regs = Regs {
        pc,
        sp,
        bp: Some(bp),
    };
    let found = scan::best_into(
        image.tables.as_ref(),
        &image.code,
        stack,
        Some(regs),
        &mut frames[first..],
    );
    let all = &frames[..first + found];
    // An address past the image (a shared library's) has no offset in it.
    let inside = all.iter().take_while(|&&f| image.code.holds(f)).count();
    Some(scan::offsets_into(&all[..inside], image.base, field))
}

#[cfg(test)]
#[path = "frames.test.rs"]
mod tests;
