use std::alloc::{GlobalAlloc, Layout, System};
use std::os::fd::IntoRawFd;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;
use crate::linux::platform::{FdOut, StderrOut, install_fault_handlers, number_call};
use crate::log::{Log, wall_clock};

/// The test binary's allocator: the system's, counting each thread's calls, and ending the
/// process with status 99 at a call of a thread that forbade them.
struct Watched;

thread_local! {
    static CALLS: Cell<u64> = const { Cell::new(0) };
    static FORBIDDEN: Cell<bool> = const { Cell::new(false) };
}

/// The status of a child whose fault handler allocated.
const ALLOCATED: i32 = 99;

fn note_call() {
    let _ = CALLS.try_with(|c| c.set(c.get() + 1));
    if FORBIDDEN.try_with(Cell::get).unwrap_or(false) {
        let _ = sys::write(2, b"an allocation where none may be\n");
        crate::linux::waiter::exit(ALLOCATED);
    }
}

#[allow(unsafe_code)]
// SAFETY: every call is the system allocator's with the caller's own arguments, so each keeps
// the contract the caller relies on.
unsafe impl GlobalAlloc for Watched {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_call();
        // SAFETY: the caller keeps the contract of `alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note_call();
        // SAFETY: the caller keeps the contract of `alloc_zeroed`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note_call();
        // SAFETY: the caller keeps the contract of `dealloc`; `ptr` came from `System`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note_call();
        // SAFETY: the caller keeps the contract of `realloc`; `ptr` came from `System`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Watched = Watched;

/// A field of offsets as numbers.
fn offsets(field: &str) -> Vec<u64> {
    field
        .split(',')
        .map(|f| u64::from_str_radix(f.strip_prefix("0x").unwrap(), 16).unwrap())
        .collect()
}

/// The functions of a field's offsets, by the test binary's own symbol table; `None` where a
/// build's profile strips it.
fn names(field: &str) -> Option<Vec<String>> {
    let exe = std::fs::read("/proc/self/exe").unwrap();
    let elf = elf::ElfFile::parse(&exe, "the test binary").unwrap();
    let symbols = elf.symbols();
    if symbols.is_empty() {
        return None;
    }
    let first = elf::first_load(&elf.headers);
    Some(
        offsets(field)
            .into_iter()
            .map(|o| {
                symbols.lookup(first + o).map_or_else(
                    || format!("{o:#x}"),
                    |(s, _)| agentrun_sentry_control::demangle::display(s.name),
                )
            })
            .collect(),
    )
}

#[test]
fn the_image_reads_its_own_headers() {
    let image = image().unwrap();
    let here = panic_frames as fn() -> String as usize as u64;
    assert!(image.base <= here);
    // The base is the first mapping, file offset 0: the ELF header, however the program was
    // linked (a static position-independent one has no `PT_PHDR` to find its bias by).
    #[allow(unsafe_code)]
    // SAFETY: the first mapping of the program's own image stays mapped and unchanged while it
    // runs, and holds at least its 64-byte ELF header.
    let header = unsafe { std::slice::from_raw_parts(image.base as *const u8, 4) };
    assert_eq!(header, b"\x7fELF");
    assert!(image.code.holds(here));
    assert!(image.tables.is_some());
    assert!(image.build_id.len().is_multiple_of(2));
}

#[test]
fn a_thread_gets_its_return_addresses_as_image_offsets() {
    let frames = std::thread::spawn(panic_frames).join().unwrap();
    assert!(frames.len() <= 512);
    let found = offsets(&frames);
    // This function's caller and the thread's start beneath it.
    assert!(found.len() >= 3, "{frames}");
    let image = image().unwrap();
    for o in &found {
        assert!(image.code.holds(image.base + o), "{frames}");
    }
    // A thread that recorded its stack at its start walks the same way.
    let recorded = crate::spawn::spawn(256 * 1024, panic_frames)
        .unwrap()
        .join()
        .unwrap();
    assert!(offsets(&recorded).len() >= 3, "{recorded}");
}

#[test]
fn the_frames_name_the_callers_by_the_binary_s_own_symbols() {
    let frames = std::thread::spawn(panic_frames).join().unwrap();
    let Some(names) = names(&frames) else {
        return;
    };
    // The closure the thread runs is called from the standard library's short-backtrace
    // marker, beneath which the thread started.
    assert!(
        names.first().is_some_and(|n| n.contains("panic_frames")),
        "{frames} {names:?}"
    );
    assert!(
        names
            .iter()
            .any(|n| n.contains("__rust_begin_short_backtrace")),
        "{names:?}"
    );
    // The walk reaches the standard library's thread start; with musl it goes one frame on, into
    // the C library's own thread entry (`start`).
    let start = names.iter().rposition(|n| n.ends_with("thread_start"));
    assert!(start.is_some_and(|i| names.len() - i <= 2), "{names:?}");
}

#[test]
fn a_thread_the_sentry_starts_records_its_stack() {
    let (bounds, local) = crate::spawn::spawn(256 * 1024, || {
        let local = 0u8;
        (recorded_stack(), std::ptr::addr_of!(local) as u64)
    })
    .unwrap()
    .join()
    .unwrap();
    let (low, high) = bounds.unwrap();
    assert!(low < local && local < high, "{low:#x} {local:#x} {high:#x}");
    // The asked size, rounded to pages, with the C library's own part at most a few pages more.
    assert!(high - low >= 256 * 1024, "{low:#x} {high:#x}");
    // A thread started otherwise has none.
    assert_eq!(std::thread::spawn(recorded_stack).join().unwrap(), None);
}

/// The fault record's frames from this function's own registers, and the allocations their
/// walk made.
#[allow(unsafe_code)]
#[inline(never)]
fn fault_frames_here() -> (Option<String>, u64) {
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
    let mut field = [0u8; FRAMES_FIELD];
    let before = CALLS.get();
    let len = fault_frames(pc, sp, bp, &mut field);
    let calls = CALLS.get() - before;
    let text = len.map(|n| String::from_utf8(field[..n].to_vec()).unwrap());
    (text, calls)
}

#[test]
fn the_fault_frames_name_the_function_and_its_callers_with_no_allocation() {
    // The start reads the image before any fault.
    let image = image().unwrap();
    let (frames, calls) = crate::spawn::spawn(256 * 1024, fault_frames_here)
        .unwrap()
        .join()
        .unwrap();
    let frames = frames.unwrap();
    assert_eq!(calls, 0, "the walk allocated");
    assert!(frames.len() <= FRAMES_FIELD);
    let found = offsets(&frames);
    assert!(found.len() >= 3, "{frames}");
    for o in &found {
        assert!(image.code.holds(image.base + o), "{frames}");
    }
    if let Some(names) = names(&frames) {
        assert!(
            names
                .first()
                .is_some_and(|n| n.contains("fault_frames_here")),
            "{names:?}"
        );
        assert!(
            names
                .iter()
                .any(|n| n.contains("__rust_begin_short_backtrace")),
            "{names:?}"
        );
    }
    // A thread that recorded no stack gets no record.
    let (none, _) = std::thread::spawn(fault_frames_here).join().unwrap();
    assert_eq!(none, None);
}

/// The variable that makes the fault test's child of this binary.
const CHILD: &str = "AGENTRUN_SENTRY_FAULT_CHILD";

/// Reads the word at address 8, in the first page, which no program maps: the read faults.
#[allow(unsafe_code)]
#[inline(never)]
fn fault_here() {
    // SAFETY: the read faults before it reads anything, and the fault handler under test ends
    // the process; no memory of the program is touched.
    unsafe {
        core::arch::asm!(
            "mov {v}, qword ptr [{a}]",
            a = in(reg) 8u64,
            v = lateout(reg) _,
            options(nostack, readonly, preserves_flags),
        );
    }
}

/// The child of the fault test, run by it alone: the sentry's log to the file its variable
/// names, the fault handlers, then a fault in a thread the sentry started, while that thread
/// holds the log's every lock and forbids itself an allocation.
#[test]
fn fault_child() {
    let Some(path) = std::env::var_os(CHILD) else {
        return;
    };
    // No core file: PR_SET_DUMPABLE, 0.
    let _ = number_call(libc::SYS_prctl, &[4, 0]);
    let file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    let log = Arc::new(Log::new(
        Some(Box::new(FdOut(file.into_raw_fd()))),
        Box::new(StderrOut),
        wall_clock,
    ));
    crate::linux::start::keep_log(&log);
    install_fault_handlers();
    let faulting = crate::spawn::spawn(256 * 1024, move || {
        let held = log.hold_limits();
        FORBIDDEN.set(true);
        fault_here();
        FORBIDDEN.set(false);
        drop(held);
    })
    .unwrap();
    let _ = faulting.join();
    // Not reached: the fault ends the process.
    crate::linux::waiter::exit(98);
}

/// The value of a numeric field of a JSON log line.
fn number(line: &str, key: &str) -> u64 {
    let rest = line.split(&format!("\"{key}\":")).nth(1).unwrap();
    rest.split([',', '}']).next().unwrap().parse().unwrap()
}

#[test]
fn a_fault_writes_its_frames_with_no_allocation_and_no_lock() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let path = std::env::temp_dir().join(format!(
        "agentrun-sentry-fault-{}-{}.log",
        std::process::id(),
        now.as_nanos()
    ));
    std::fs::write(&path, b"").unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "linux::frames::tests::fault_child",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, &path)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A handler that waited for a lock would never end: the child is bounded.
    let deadline = Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("the faulting child did not end: its fault handler waits");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut err = String::new();
    std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut err).unwrap();
    let log = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_ne!(
        status.code(),
        Some(ALLOCATED),
        "the fault handler allocated (a wait for a held lock allocates too): {err}"
    );
    // The default action ran the fault again.
    assert_eq!(
        status.signal(),
        Some(libc::SIGSEGV),
        "{status:?} {err} {log}"
    );
    let fault = log
        .lines()
        .find(|l| l.contains("\"event\":\"fault\","))
        .unwrap_or_else(|| panic!("no fault record: {log}"));
    assert_eq!(number(fault, "signal"), 11, "{fault}");
    assert_eq!(number(fault, "addr"), 8, "{fault}");
    let line = log
        .lines()
        .find(|l| l.contains("\"event\":\"fault frames\","))
        .unwrap_or_else(|| panic!("no fault frames record: {log}"));
    assert!(line.contains("\"level\":\"error\""), "{line}");
    assert_eq!(number(line, "tid"), number(fault, "tid"), "{line}");
    let frames = line
        .split("\"frames\":\"")
        .nth(1)
        .and_then(|r| r.split('"').next())
        .unwrap();
    let found = offsets(frames);
    // The faulting instruction first, then its callers to the thread's start.
    assert_eq!(found[0], number(fault, "offset"), "{line} {fault}");
    assert!(found.len() >= 3, "{line}");
    if let Some(names) = names(frames) {
        assert!(
            names.first().is_some_and(|n| n.contains("fault_here")),
            "{names:?}"
        );
        assert!(names.iter().any(|n| n.contains("fault_child")), "{names:?}");
    }
}
