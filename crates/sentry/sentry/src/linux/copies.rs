//! Argument copies: the descriptors of page 0 that name the arguments the switcher copies into
//! page 1 at a system call exit, and a handler's lookup of a copy. A copy serves a handler only
//! where it starts at the address asked, is of the kind asked (a string, or bytes at least as long
//! as asked) and lies within the first 2,048 bytes of page 1; otherwise the handler reads the
//! application's memory by a request.

use std::sync::atomic::Ordering;

use agentrun_aspace_sys::copies::{ArgCopy, CopyDescriptor, CopyKind, DESCRIBED_CALLS};
use agentrun_aspace_sys::device::PageMapping;
use agentrun_aspace_sys::page::{
    ARG_COPY_SLOTS, DATA_PAGE_OFFSET, PAGE_SIZE, THREAD_PAGES_SIZE, offsets,
};

/// The bytes of page 1 the copies use.
const ROOM: usize = 2048;
/// One argument-copy slot: address, length, offset.
const SLOT: usize = 16;
/// The length of a slot that was not copied.
const NOT_COPIED: u32 = u32::MAX;
/// The words of the thread's two pages, taken with one range check.
const PAGE_WORDS: usize = THREAD_PAGES_SIZE / 8;

// The count is the high half of its word; a slot is two words: the address, then the length (low
// half) and the offset (high half).
const _: () = {
    assert!(offsets::ARG_COPY_COUNT % 8 == 4);
    assert!(offsets::ARG_COPIES.is_multiple_of(8));
    assert!(SLOT == 16);
    assert!(offsets::ARG_COPIES + SLOT * ARG_COPY_SLOTS <= PAGE_SIZE);
    assert!(DATA_PAGE_OFFSET + ROOM <= THREAD_PAGES_SIZE);
    assert!(cfg!(target_endian = "little"));
};

/// A copy a lookup does not serve.
pub const NO_COPY: u8 = 0;
/// A copy that serves a string.
pub const STRING: u8 = 1;
/// A copy that serves bytes: fixed or sized.
pub const BYTES: u8 = 2;

const fn s(i: u8) -> Option<ArgCopy> {
    Some(ArgCopy::string(i))
}

const fn f(i: u8, class: u8) -> Option<ArgCopy> {
    Some(ArgCopy::fixed(i, class))
}

/// The calls whose arguments the switcher copies, with their descriptors: a path or an
/// attribute name is a string; a fixed buffer takes the smallest size class that holds it; a
/// buffer the next argument sizes is a sized copy; `rt_sigreturn` takes 512 bytes at the stack
/// pointer.
pub const TABLE: &[(u32, Option<ArgCopy>, Option<ArgCopy>)] = &[
    // open, stat, lstat, access, execve, chdir, mkdir, rmdir, unlink, readlink, chmod, chown,
    // lchown, creat, truncate, statfs, chroot, listxattr, llistxattr: the path.
    (2, s(0), None),
    (4, s(0), None),
    (6, s(0), None),
    (21, s(0), None),
    (59, s(0), None),
    (80, s(0), None),
    (83, s(0), None),
    (84, s(0), None),
    (87, s(0), None),
    (89, s(0), None),
    (90, s(0), None),
    (92, s(0), None),
    (94, s(0), None),
    (85, s(0), None),
    (76, s(0), None),
    (137, s(0), None),
    (161, s(0), None),
    (194, s(0), None),
    (195, s(0), None),
    // rename, link, symlink: two paths.
    (82, s(0), s(1)),
    (86, s(0), s(1)),
    (88, s(0), s(1)),
    // The `*at` calls of one path: the second argument.
    (257, s(1), None),
    (258, s(1), None),
    (262, s(1), None),
    (263, s(1), None),
    (267, s(1), None),
    (269, s(1), None),
    (439, s(1), None),
    (332, s(1), None),
    (437, s(1), None),
    (268, s(1), None),
    (452, s(1), None),
    (260, s(1), None),
    (280, s(1), None),
    // renameat, renameat2, linkat: arguments 1 and 3.
    (264, s(1), s(3)),
    (316, s(1), s(3)),
    (265, s(1), s(3)),
    // symlinkat: arguments 0 and 2.
    (266, s(0), s(2)),
    // The path calls of attributes: the path and the name.
    (191, s(0), s(1)),
    (192, s(0), s(1)),
    (188, s(0), s(1)),
    (189, s(0), s(1)),
    (197, s(0), s(1)),
    (198, s(0), s(1)),
    // The descriptor calls of attributes: the name.
    (193, s(1), None),
    (190, s(1), None),
    (199, s(1), None),
    // poll: the first eight entries; ppoll: them and the timeout.
    (7, f(0, 3), None),
    (271, f(0, 3), f(2, 1)),
    // select, pselect6: the read set and the timeout.
    (23, f(1, 4), f(4, 1)),
    (270, f(1, 4), f(4, 1)),
    // sendmsg, recvmsg, sendmmsg: the (first) message header; recvmmsg: it and the timeout.
    (46, f(1, 3), None),
    (47, f(1, 3), None),
    (307, f(1, 3), None),
    (299, f(1, 3), f(4, 1)),
    // getsockopt: the caller's length; getsockname, getpeername: the same.
    (55, f(4, 0), None),
    (51, f(2, 0), None),
    (52, f(2, 0), None),
    // rt_sigtimedwait: the set and the timeout.
    (128, f(0, 0), f(2, 1)),
    // capget: the header.
    (125, f(0, 0), None),
    // sigaltstack: the structure.
    (131, f(0, 2), None),
    // prlimit64, setrlimit: the new limit.
    (302, f(2, 1), None),
    (160, f(1, 1), None),
    // setitimer; timer_settime, timerfd_settime: the new value.
    (38, f(1, 2), None),
    (223, f(2, 2), None),
    (286, f(2, 2), None),
    // nanosleep, clock_nanosleep: the request.
    (35, f(0, 1), None),
    (230, f(2, 1), None),
    // rt_sigaction: the new action; rt_sigprocmask: the new set.
    (13, f(1, 2), None),
    (14, f(1, 0), None),
    // epoll_ctl: the event.
    (233, f(3, 1), None),
    // connect, bind: the address; setsockopt: the value.
    (42, Some(ArgCopy::sized(1)), None),
    (49, Some(ArgCopy::sized(1)), None),
    (54, Some(ArgCopy::sized(3)), None),
    // readv, writev, preadv, pwritev: the first four buffers.
    (19, f(1, 3), None),
    (20, f(1, 3), None),
    (295, f(1, 3), None),
    (296, f(1, 3), None),
    // fcntl: the lock of the lock commands.
    (72, f(2, 2), None),
    // rt_sigreturn: the frame's context at the stack pointer.
    (15, Some(ArgCopy::stack(6)), None),
];

/// The table's descriptors by call number, built when the sentry compiles.
static BY_CALL: [u16; DESCRIBED_CALLS as usize] = {
    let mut by_call = [0u16; DESCRIBED_CALLS as usize];
    let mut i = 0;
    while i < TABLE.len() {
        let (nr, a, b) = TABLE[i];
        if nr < DESCRIBED_CALLS {
            by_call[nr as usize] = CopyDescriptor::new(a, b).0;
        }
        i += 1;
    }
    by_call
};

const fn serves(copy: Option<ArgCopy>) -> u8 {
    match copy {
        Some(ArgCopy {
            kind: CopyKind::String,
            ..
        }) => STRING,
        Some(ArgCopy {
            kind: CopyKind::Fixed { .. } | CopyKind::Sized,
            ..
        }) => BYTES,
        _ => NO_COPY,
    }
}

/// What each copy of each call serves, decoded from its descriptor when the sentry compiles.
static SERVES: [[u8; 2]; DESCRIBED_CALLS as usize] = {
    let mut kinds = [[NO_COPY; 2]; DESCRIBED_CALLS as usize];
    let mut nr = 0;
    while nr < DESCRIBED_CALLS as usize {
        let [a, b] = CopyDescriptor(BY_CALL[nr]).copies();
        kinds[nr] = [serves(a), serves(b)];
        nr += 1;
    }
    kinds
};

/// The descriptor of call `nr`.
#[inline]
pub fn descriptor(nr: u64) -> CopyDescriptor {
    usize::try_from(nr)
        .ok()
        .and_then(|n| BY_CALL.get(n))
        .map_or(CopyDescriptor::NONE, |&d| CopyDescriptor(d))
}

/// What the copies of call `nr` serve: [`NO_COPY`], [`STRING`] or [`BYTES`] each.
pub fn serves_of(nr: u64) -> [u8; 2] {
    usize::try_from(nr)
        .ok()
        .and_then(|n| SERVES.get(n))
        .copied()
        .unwrap_or([NO_COPY; 2])
}

/// Writes the table's descriptors into page 0. An answer mark another call's high byte holds
/// stays: no call of the table is answered.
pub fn write_table(m: &PageMapping) -> bool {
    for &(nr, a, b) in TABLE {
        if nr >= DESCRIBED_CALLS {
            continue;
        }
        let d = CopyDescriptor::new(a, b).0;
        let at = offsets::COPY_DESCRIPTORS + 2 * nr as usize;
        let Some(word) = m.word32(at & !3) else {
            return false;
        };
        let shift = if at & 3 == 0 { 0 } else { 16 };
        let old = word.load(Ordering::Relaxed);
        word.store(
            (old & !(0xFFFF << shift)) | (u32::from(d) << shift),
            Ordering::Release,
        );
    }
    true
}

/// Where the copy of `addr` lies in page 1 for call `nr` (its offset and length): the first
/// processed slots, a matching address and kind, within the room; a byte copy at least `want`
/// bytes long. The pages are taken with one range check.
#[inline]
pub fn lookup(
    m: &PageMapping,
    nr: u64,
    addr: u64,
    string: bool,
    want: usize,
) -> Option<(usize, usize)> {
    let kinds = SERVES.get(usize::try_from(nr).ok()?)?;
    let words = m.words64::<PAGE_WORDS>(0)?;
    let count = (words[offsets::ARG_COPY_COUNT / 8].load(Ordering::Acquire)
        >> (8 * (offsets::ARG_COPY_COUNT % 8))) as u32 as usize;
    for (k, &kind) in kinds.iter().enumerate().take(count.min(2)) {
        if kind == NO_COPY {
            continue;
        }
        let slot = (offsets::ARG_COPIES + SLOT * k) / 8;
        let at = words[slot].load(Ordering::Relaxed);
        let sized = words[slot + 1].load(Ordering::Relaxed);
        let (len, off) = (sized as u32, (sized >> 32) as usize);
        if at != addr || len == NOT_COPIED {
            continue;
        }
        let len = len as usize;
        let kind_ok = if kind == STRING {
            string
        } else {
            !string && len >= want
        };
        let end = off.checked_add(len)?.checked_add(usize::from(string))?;
        if kind_ok && end <= ROOM && off.is_multiple_of(8) {
            return Some((off, len));
        }
    }
    None
}

/// Appends the `len` bytes of page 1 at `off` to `out`, by words; `false`, with `out` as it
/// was, past the pages.
#[inline]
pub fn append(m: &PageMapping, off: usize, len: usize, out: &mut Vec<u8>) -> bool {
    m.append_bytes(DATA_PAGE_OFFSET + off, len, out)
}

/// Fills `buf` from the bytes of page 1 at `off` with one plain copy; `false`, with `buf` as it
/// was, past the pages.
#[allow(unsafe_code)]
#[inline]
pub fn read(m: &PageMapping, off: usize, buf: &mut [u8]) -> bool {
    // SAFETY: `m` is the calling thread's own pages (a lookup names only them), and the switcher
    // writes the copies' room of page 1 only inside this thread's own enter, which does not run
    // during the copy; no other thread writes it.
    unsafe { m.load_private(DATA_PAGE_OFFSET + off, buf) }
}

/// Drops the copies of the last exit: the count becomes 0.
pub fn drop_all(m: &PageMapping) {
    if let Some(w) = m.word32(offsets::ARG_COPY_COUNT) {
        w.store(0, Ordering::Relaxed);
    }
}

#[cfg(test)]
#[path = "copies.test.rs"]
mod tests;
