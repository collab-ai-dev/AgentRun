//! The lines that a test guest's sentry writes on standard error for its calls: with the
//! `trace-calls` feature one as a call starts and one as it ends, with `report-refusals` one for
//! each call that answers `EPERM` or `EACCES`. A build with neither has nothing of this module.

use std::cell::Cell;
use std::time::{Duration, Instant};

use crate::context::ThreadContext;
use crate::platform::Errno;
use crate::sys::nr;

/// Whether the lines of each call are written.
const TRACES: bool = cfg!(any(test, feature = "trace-calls"));
/// Whether the line of a refused call is written.
const REPORTS: bool = cfg!(any(test, feature = "report-refusals"));

/// A call that programs make all the time writes its end alone, and only from here on.
const SLOW: Duration = Duration::from_millis(100);

/// The highest errno that a result in `rax` stands for.
const ERRNO_MAX: u64 = 4095;

thread_local! {
    /// When the call that this thread serves started.
    static STARTED: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn is_frequent(call: u64) -> bool {
    [nr::FUTEX, nr::CLOCK_GETTIME]
        .map(u64::from)
        .contains(&call)
}

/// A call starts: its line, and its time.
pub(crate) fn started(ctx: &ThreadContext) {
    if !TRACES {
        return;
    }
    let call = ctx.call.nr;
    if !is_frequent(call) {
        let (pid, tid) = (ctx.process.id(), ctx.thread.id());
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| ctx.arg(i));
        write_line(&format!(
            "agentrun-sentry-trace: {pid} {tid} > {call} {a:#x} {b:#x} {c:#x} {d:#x}"
        ));
    }
    STARTED.set(Some(Instant::now()));
}

/// The call ended with `rax`.
pub(crate) fn ended(ctx: &ThreadContext, rax: u64) {
    let (pid, tid, call) = (ctx.process.id(), ctx.thread.id(), ctx.call.nr);
    let errno = rax.wrapping_neg();
    let errno = (1..=ERRNO_MAX).contains(&errno).then_some(errno);
    if let (true, Some(start)) = (TRACES, STARTED.take()) {
        let took = start.elapsed();
        if !is_frequent(call) || took >= SLOW {
            let result = errno.map_or_else(|| format!("{rax:#x}"), |errno| format!("-{errno}"));
            write_line(&format!(
                "agentrun-sentry-trace: {pid} {tid} < {call} {result} {}",
                took.as_micros()
            ));
        }
    }
    let refused = [Errno::EPERM, Errno::EACCES].map(|e| u64::from(e.0.unsigned_abs()));
    if let (true, Some(errno)) = (REPORTS, errno.filter(|errno| refused.contains(errno))) {
        let (a, b) = (ctx.arg(0), ctx.arg(1));
        write_line(&format!(
            "agentrun-sentry-refusal: {pid} {call} {a:#x} {b:#x} {errno}"
        ));
    }
}

/// Writes one line in one piece: the lines of two threads do not mix.
#[cfg(not(test))]
fn write_line(line: &str) {
    use std::io::Write as _;
    // A test guest without a reader of its standard error goes on without the line.
    let _ = std::io::stderr()
        .lock()
        .write_all(format!("{line}\n").as_bytes());
}

#[cfg(test)]
thread_local! {
    /// The lines of the calls that this thread serves, once a test asked for them.
    static LINES: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn write_line(line: &str) {
    LINES.with_borrow_mut(|lines| {
        if let Some(lines) = lines {
            lines.push(line.to_owned());
        }
    });
}

#[cfg(test)]
#[path = "callrecord.test.rs"]
mod tests;
