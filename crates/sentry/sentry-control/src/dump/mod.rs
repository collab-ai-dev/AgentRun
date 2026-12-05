//! The dump tool: reads a sentry from outside with no ptrace, only its `/proc` files (`maps`,
//! `mem`, each task's `stat`, `syscall`, `status` and `stack`), and, with a control socket, the
//! tenant threads of a `Threads` reply. It prints one header line, a block of lines a thread
//! (its state, its tenant, its kernel stack, its user frames by an `.eh_frame` walk or a stack
//! scan) and the locks the threads wait for: the standard library's by the word a waiter waits
//! on, `parking_lot`'s (whose waiters park on a word of their own) by the place that takes them.

pub mod proc;

use std::fmt::Write as _;
use std::path::PathBuf;

use snafu::{OptionExt, ResultExt, ensure};

use self::proc::{HostCall, Mapping, Source, Stat};
pub use self::proc::{ProcFs, parse_maps, parse_stat, parse_syscall};
use crate::demangle;
use crate::elf::{ElfFile, Symbols, first_load, hex};
use crate::error::{DumpReadSnafu, Error, NoImageSnafu, SymbolsBuildIdSnafu};
use crate::reply::ThreadInfo;
use crate::scan::{Chain, Code, chain};
use crate::unwind::{Regs, Stack, Tables};

/// Frames of one walk at most.
pub const MAX_FRAMES: usize = 64;
/// Scanned words at most.
pub const MAX_SCAN: usize = 64;
/// The bytes of a stack read at most.
pub const STACK_BOUND: u64 = 256 * 1024;
/// Lines of a kernel stack at most.
pub const KERNEL_LINES: usize = 16;
/// The read and write timeout on the control socket.
pub const CONTROL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
/// A chain shorter than this also prints its scanned words.
const SHORT_CHAIN: usize = 3;
const PAGE: u64 = 4096;
/// x86_64's `futex`.
const FUTEX: i64 = 202;

/// The dump tool's arguments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DumpOptions {
    /// The sentry or its waiter.
    pub pid: i32,
    pub control: Option<PathBuf>,
    pub symbols: Option<PathBuf>,
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn read_text(source: &dyn Source, path: &str) -> Option<String> {
    source.read(path).ok().map(|b| lossy(&b))
}

/// The sentry that `pid` names: `pid` itself, or, where `pid` is the waiter, its one child that
/// runs the same executable (device and inode) and is no broker. The children come from the
/// kernel's `children` list, or from the parents of every process where it keeps none.
pub fn resolve(source: &dyn Source, pid: i32) -> i32 {
    let children: Vec<i32> = match read_text(source, &format!("{pid}/task/{pid}/children")) {
        Some(text) => text
            .split_whitespace()
            .filter_map(|w| w.parse().ok())
            .collect(),
        None => source
            .numbers("")
            .unwrap_or_default()
            .into_iter()
            .filter(|p| {
                read_text(source, &format!("{p}/stat"))
                    .and_then(|t| parse_stat(&t))
                    .is_some_and(|s| s.ppid == pid)
            })
            .collect(),
    };
    let Ok(id) = source.file_id(&format!("{pid}/exe")) else {
        return pid;
    };
    let same: Vec<i32> = children
        .into_iter()
        .filter(|c| source.file_id(&format!("{c}/exe")).is_ok_and(|i| i == id))
        .filter(|c| {
            source
                .read(&format!("{c}/cmdline"))
                .is_ok_and(|line| !line.split(|&b| b == 0).any(|w| w == b"--netns-broker"))
        })
        .collect();
    match same.as_slice() {
        [one] => *one,
        _ => pid,
    }
}

/// Names addresses: an offset of the image with its function, or the bare address outside it.
struct Namer<'a> {
    base: u64,
    end: u64,
    bias: u64,
    symbols: &'a Symbols<'a>,
}

impl Namer<'_> {
    fn inside(&self, addr: u64) -> bool {
        self.base <= addr && addr < self.end
    }

    fn function(&self, addr: u64) -> Option<String> {
        if !self.inside(addr) {
            return None;
        }
        let (sym, _) = self.symbols.lookup(addr.wrapping_sub(self.bias))?;
        Some(demangle::display(sym.name))
    }

    /// `+<offset> <function>+<within>`, `+<offset>` with no symbol, or the address.
    fn frame(&self, addr: u64) -> String {
        if !self.inside(addr) {
            return format!("{addr:#x}");
        }
        let mut s = format!("+{:#x}", addr - self.base);
        if let Some((sym, within)) = self.symbols.lookup(addr.wrapping_sub(self.bias)) {
            let _ = write!(s, " {}+{within:#x}", demangle::display(sym.name));
        }
        s
    }
}

/// Whether a function is the standard library's wait for a contended lock.
fn is_contended_lock(name: &str) -> bool {
    let name = name.trim_start_matches('<');
    name.starts_with("std::")
        && ["::lock_contended", "::read_contended", "::write_contended"]
            .iter()
            .any(|n| name.contains(n))
}

/// The takes of a `parking_lot` lock that park their caller: the slow path of a mutex's take (a
/// fair mutex's too) and of a read-write lock's.
const PARKED_TAKES: [&str; 5] = [
    "::lock_slow",
    "::lock_exclusive_slow",
    "::lock_shared_slow",
    "::lock_upgradable_slow",
    "::upgrade_slow",
];

/// Whether a function is `parking_lot`'s wait for a contended lock. A condition variable's wait
/// is none: its thread waits for a notification, not for a lock.
fn is_parked_lock(name: &str) -> bool {
    let name = name.trim_start_matches('<');
    name.starts_with("parking_lot::") && PARKED_TAKES.iter().any(|t| name.ends_with(t))
}

/// Whether a function is `parking_lot`'s lock code: its own, its parking core's, or the lock
/// interface its locks implement.
fn is_parked_lock_code(name: &str) -> bool {
    let name = name.trim_start_matches('<');
    ["parking_lot::", "parking_lot_core::", "lock_api::"]
        .iter()
        .any(|p| name.starts_with(p))
}

/// What a waiter waits for: the standard library's lock by its futex word, or a `parking_lot`
/// lock by the place that takes it (the return address into the function that locks). Words
/// come before places where counts are equal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum LockKey {
    Word(u64),
    Site(u64),
}

/// Whether a function is the standard library's lock code.
fn is_lock_code(name: &str) -> bool {
    let name = name.trim_start_matches('<');
    [
        "std::sys::sync::",
        "std::sys::locks::",
        "std::sys::unix::locks::",
        "std::sys::pal::unix::futex::",
        "std::sys::pal::unix::locks::",
        "std::sys::futex::",
        "std::sync::mutex::",
        "std::sync::rwlock::",
        "std::sync::poison::",
    ]
    .iter()
    .any(|p| name.starts_with(p))
}

/// One thread as read.
struct Thread {
    tid: i32,
    sentry_tid: Option<i32>,
    stat: Stat,
    call: Option<HostCall>,
    kernel: Vec<String>,
    /// The user stack's chain; `None` where the stack does not read.
    chain: Option<Chain>,
}

impl Thread {
    /// The ID the sentry names this thread by.
    fn own_id(&self) -> i32 {
        self.sentry_tid.unwrap_or(self.tid)
    }
}

fn read_stack(source: &dyn Source, pid: i32, sp: u64, maps: &[Mapping]) -> Option<Stack> {
    let m = maps.iter().find(|m| m.start <= sp && sp < m.end)?;
    let end = m.end.min(sp.saturating_add(STACK_BOUND));
    let mem = format!("{pid}/mem");
    let mut bytes = Vec::new();
    let mut at = sp;
    while at < end {
        let next = ((at / PAGE + 1) * PAGE).min(end);
        let mut page = vec![0u8; usize::try_from(next - at).ok()?];
        match source.read_at(&mem, at, &mut page) {
            Ok(n) if n == page.len() => bytes.extend_from_slice(&page),
            _ => break,
        }
        at = next;
    }
    (!bytes.is_empty()).then_some(Stack { start: sp, bytes })
}

/// Where a tenant thread stands.
fn tenant_place(t: &ThreadInfo) -> &'static str {
    if t.in_application {
        "in its application"
    } else if t.waiting {
        "waiting for the tenant"
    } else {
        "in the sentry"
    }
}

/// The dump of the sentry `pid` names (it or its waiter), with the tenant threads of a
/// `Threads` reply and the bytes of a symbol file, whose build ID must equal the sentry's.
pub fn dump(
    source: &dyn Source,
    pid: i32,
    tenants: &[ThreadInfo],
    symbols: Option<&[u8]>,
) -> Result<String, Error> {
    let pid = resolve(source, pid);
    let read = |path: String| -> Result<Vec<u8>, Error> {
        source.read(&path).context(DumpReadSnafu {
            path: format!("/proc/{path}"),
        })
    };
    let exe_link = format!("{pid}/exe");
    let exe_path = lossy(&source.read_link(&exe_link).context(DumpReadSnafu {
        path: format!("/proc/{exe_link}"),
    })?);
    let exe_bytes = read(exe_link)?;
    let elf = ElfFile::parse(&exe_bytes, &exe_path)?;
    let build_id = elf.build_id().unwrap_or_default();
    let maps = parse_maps(&lossy(&read(format!("{pid}/maps"))?));

    // 1. The image: the mappings of the executable's path, its base the offset-0 one.
    let plain = exe_path.strip_suffix(" (deleted)").unwrap_or(&exe_path);
    let image: Vec<&Mapping> = maps
        .iter()
        .filter(|m| m.path.strip_suffix(" (deleted)").unwrap_or(&m.path) == plain)
        .collect();
    let base = image
        .iter()
        .find(|m| m.offset == 0)
        .map(|m| m.start)
        .context(NoImageSnafu {
            pid,
            exe: exe_path.clone(),
        })?;
    let end = image.iter().map(|m| m.end).max().unwrap_or(base);
    let bias = base.wrapping_sub(first_load(&elf.headers));
    let code_ranges = image
        .iter()
        .filter(|m| m.exec)
        .map(|m| (m.start, m.end))
        .collect();
    let code = Code::new(elf.image(), bias, code_ranges);

    // 2. The symbols, of the symbol file or the executable; the tables of the executable.
    let symbol_file;
    let symbols = match symbols {
        Some(bytes) => {
            symbol_file = ElfFile::parse(bytes, "the symbol file")?;
            let found = symbol_file.build_id().unwrap_or_default();
            ensure!(
                found == build_id,
                SymbolsBuildIdSnafu {
                    found: hex(found),
                    expected: hex(build_id),
                }
            );
            symbol_file.symbols()
        }
        None => elf.symbols(),
    };
    let tables = elf.eh_frame_hdr().and_then(|h| Tables::new(elf.image(), h));
    let namer = Namer {
        base,
        end,
        bias,
        symbols: &symbols,
    };

    let mut out = format!(
        "sentry {pid} binary {exe_path} build-id {} base {base:#x}{}\n",
        hex(build_id),
        if symbols.is_empty() {
            " (no symbols)"
        } else {
            ""
        }
    );

    // 3 and 4. Each thread, by rising ID.
    let tids = source
        .numbers(&format!("{pid}/task"))
        .context(DumpReadSnafu {
            path: format!("/proc/{pid}/task"),
        })?;
    let mut threads = Vec::new();
    for tid in tids {
        let task = format!("{pid}/task/{tid}");
        let Some(stat) = read_text(source, &format!("{task}/stat")).and_then(|t| parse_stat(&t))
        else {
            // The thread ended while the dump read.
            continue;
        };
        let sentry_tid = read_text(source, &format!("{task}/status"))
            .and_then(|s| proc::innermost_nspid(&s))
            .filter(|&n| n != tid);
        let call = read_text(source, &format!("{task}/syscall")).and_then(|t| parse_syscall(&t));
        let kernel = read_text(source, &format!("{task}/stack"))
            .map(|t| proc::kernel_lines(&t, KERNEL_LINES))
            .unwrap_or_default();
        let chain = match &call {
            Some(HostCall::In { sp, pc, .. }) => read_stack(source, pid, *sp, &maps).map(|stack| {
                let regs = Regs {
                    pc: *pc,
                    sp: *sp,
                    bp: None,
                };
                chain(
                    tables.as_ref(),
                    &code,
                    &stack,
                    Some(regs),
                    MAX_FRAMES,
                    MAX_SCAN,
                )
            }),
            _ => None,
        };
        threads.push(Thread {
            tid,
            sentry_tid,
            stat,
            call,
            kernel,
            chain,
        });
    }
    for t in &threads {
        render_thread(&mut out, t, tenants, &namer);
    }
    render_locks(&mut out, &threads, &namer);
    Ok(out)
}

fn render_thread(out: &mut String, t: &Thread, tenants: &[ThreadInfo], namer: &Namer<'_>) {
    let _ = write!(out, "\nthread {} {}", t.tid, t.stat.comm);
    if let Some(n) = t.sentry_tid {
        let _ = write!(out, " sentry-tid {n}");
    }
    let _ = write!(
        out,
        " state {} cpu {} ms",
        t.stat.state,
        t.stat.ticks.saturating_mul(10)
    );
    match &t.call {
        Some(HostCall::Running) => out.push_str(" running"),
        Some(HostCall::In { nr, args, pc, .. }) => {
            let _ = write!(out, " host-call {nr}");
            if *nr == FUTEX
                && let Some(word) = args.first()
            {
                let _ = write!(out, " futex {word:#x}");
            }
            let _ = write!(out, " pc {}", namer.frame(*pc));
        }
        None => {}
    }
    out.push('\n');
    for tenant in tenants.iter().filter(|x| x.host_tid == t.own_id()) {
        let _ = write!(
            out,
            "  tenant pid {} tid {} {} {}",
            tenant.pid,
            tenant.tid,
            tenant.comm,
            tenant_place(tenant)
        );
        if let Some(nr) = tenant.call {
            let _ = write!(out, " call {nr}");
        }
        out.push('\n');
    }
    for line in &t.kernel {
        let _ = writeln!(out, "  kernel {line}");
    }
    if let Some(HostCall::In { .. }) = t.call {
        match &t.chain {
            None => out.push_str("  (the stack cannot be read)\n"),
            Some(c) => {
                for f in &c.frames {
                    let _ = writeln!(out, "  frame {}", namer.frame(*f));
                }
                if c.frames.len() < SHORT_CHAIN {
                    for w in &c.scanned {
                        let _ = writeln!(out, "  scan {}", namer.frame(*w));
                    }
                }
            }
        }
    }
}

/// The locks waited for (the dump's last step): each thread in `futex` whose chain holds the
/// standard library's contended lock, under its futex word, and each whose chain holds
/// `parking_lot`'s, under the place that takes the lock; the most waited lock first.
fn render_locks(out: &mut String, threads: &[Thread], namer: &Namer<'_>) {
    let mut locks: Vec<(LockKey, Vec<(&Thread, String)>)> = Vec::new();
    for t in threads {
        let Some((key, from)) = waits_for(t, namer) else {
            continue;
        };
        match locks.iter_mut().find(|(k, _)| *k == key) {
            Some((_, list)) => list.push((t, from)),
            None => locks.push((key, vec![(t, from)])),
        }
    }
    locks.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
    out.push_str("\nlocks waited for\n");
    for (key, waiters) in &locks {
        match *key {
            LockKey::Word(word) => {
                let _ = write!(out, "lock {word:#x}");
                if namer.inside(word)
                    && let Some((sym, within)) = namer.symbols.lookup(word.wrapping_sub(namer.bias))
                {
                    let _ = write!(out, " {}+{within:#x}", demangle::display(sym.name));
                }
            }
            LockKey::Site(site) => {
                let _ = write!(out, "lock at {}", namer.frame(site));
            }
        }
        let _ = writeln!(out, ": {} threads", waiters.len());
        for (t, from) in waiters {
            let _ = write!(out, "  thread {}", t.tid);
            if let Some(n) = t.sentry_tid {
                let _ = write!(out, " sentry-tid {n}");
            }
            let _ = writeln!(out, " from {from}");
        }
    }
}

/// The lock a thread in `futex` waits for, and the function that takes it: the first frame past
/// the lock's wait that is not lock code (`?` where there is none). A chain that holds neither
/// kind of wait waits for no lock.
fn waits_for(t: &Thread, namer: &Namer<'_>) -> Option<(LockKey, String)> {
    let (Some(HostCall::In { nr, args, .. }), Some(c)) = (&t.call, &t.chain) else {
        return None;
    };
    let word = *args.first().filter(|_| *nr == FUTEX)?;
    let names: Vec<Option<String>> = c.frames.iter().map(|&f| namer.function(f)).collect();
    let held = |wait: fn(&str) -> bool| names.iter().position(|n| n.as_deref().is_some_and(wait));
    let (at, parked) = match held(is_contended_lock) {
        Some(at) => (at, false),
        None => (held(is_parked_lock)?, true),
    };
    let code = if parked {
        is_parked_lock_code
    } else {
        is_lock_code
    };
    let caller = c
        .frames
        .iter()
        .zip(&names)
        .skip(at + 1)
        .find(|(_, n)| !n.as_deref().is_some_and(code));
    let from = caller.map_or_else(
        || "?".to_owned(),
        |(&f, n)| n.clone().unwrap_or_else(|| namer.frame(f)),
    );
    let key = if parked {
        // Where no caller is known, the wait's own frame stands for the place.
        LockKey::Site(caller.map_or(c.frames[at], |(&f, _)| f))
    } else {
        LockKey::Word(word)
    };
    Some((key, from))
}

/// Runs the dump tool on this host's `/proc`: asks the control socket for the tenant threads
/// (a refused connection writes one line to `err` and the dump goes on without them), reads
/// the symbol file, and writes the dump to `out`.
#[cfg(target_os = "linux")]
pub fn run(
    options: &DumpOptions,
    out: &mut dyn std::io::Write,
    err: &mut dyn std::io::Write,
) -> Result<(), Error> {
    let tenants = match &options.control {
        Some(path) => match control_threads(path) {
            Ok(list) => list,
            Err(e) => {
                let _ = writeln!(
                    err,
                    "agentrun-sentry: the dump has no tenant threads: {}: {e}",
                    path.display()
                );
                Vec::new()
            }
        },
        None => Vec::new(),
    };
    let symbols = match &options.symbols {
        Some(path) => Some(std::fs::read(path).context(DumpReadSnafu {
            path: path.display().to_string(),
        })?),
        None => None,
    };
    let text = dump(
        &ProcFs::new("/proc"),
        options.pid,
        &tenants,
        symbols.as_deref(),
    )?;
    out.write_all(text.as_bytes())
        .context(crate::error::DumpWriteSnafu)
}

#[cfg(target_os = "linux")]
fn control_threads(path: &std::path::Path) -> Result<Vec<ThreadInfo>, Error> {
    use crate::reply::Reply;
    use crate::request::Request;
    let mut client = crate::client::ControlClient::connect(path, Some(CONTROL_TIMEOUT))?;
    match client.call(&Request::Threads, &[])? {
        Reply::Threads(report) => Ok(report.threads),
        other => crate::error::UnexpectedSnafu { kind: other.kind() }.fail(),
    }
}

/// The dump reads a Linux `/proc`; another host refuses it.
#[cfg(not(target_os = "linux"))]
pub fn run(
    _options: &DumpOptions,
    _out: &mut dyn std::io::Write,
    _err: &mut dyn std::io::Write,
) -> Result<(), Error> {
    crate::error::UnsupportedSnafu {
        what: "the dump tool reads the /proc of a Linux host",
    }
    .fail()
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
