//! The waiter: the parent of the confinement's fork. It logs the sentry's start, closes every
//! descriptor but its own few, confines itself to `CAP_KILL` and six calls, and waits for the
//! sentry's end, whose status it takes as its own. The launcher stops the sentry by a kill of
//! the waiter: the parent-death signal ends the sentry.

use agentrun_sentry_kernel::log::{Level, Limit, Value};

use super::host::capset;
use super::sys::{self, args, call, plain};
use crate::filter::plain::waiter as waiter_filter;
use crate::log::Log;
use crate::plan::{WAITER_CAPS, close_gaps};

/// Runs the waiter of `child`; never returns.
pub fn run(child: i32, pipe: i32, log: &Log, log_fd: Option<i32>) -> ! {
    log.write(
        Level::Info,
        Limit::None,
        "sentry started",
        &[("pid", Value::Int(i64::from(child)))],
    );
    let mut keep = vec![pipe];
    keep.extend(log_fd);
    for (lo, hi) in close_gaps(&keep) {
        if let Err(e) = plain(436, args(&[u64::from(lo), u64::from(hi), 0])) {
            log.write(
                Level::Error,
                Limit::None,
                "waiter cannot close its descriptors",
                &[("errno", Value::Int(i64::from(e.0)))],
            );
            end(child, 1);
        }
    }
    if let Err(message) = confine() {
        log.write(
            Level::Error,
            Limit::None,
            "waiter cannot confine itself",
            &[("error", Value::Str(&message))],
        );
        end(child, 1);
    }
    let code = match wait(child) {
        Some(status) if libc::WIFSIGNALED(status) => {
            let signo = libc::WTERMSIG(status);
            log.write(
                Level::Error,
                Limit::None,
                "sentry ended",
                &[
                    ("pid", Value::Int(i64::from(child))),
                    ("signal", Value::Int(i64::from(signo))),
                ],
            );
            128 + signo
        }
        Some(status) => {
            let code = libc::WEXITSTATUS(status);
            log.write(
                Level::Info,
                Limit::None,
                "sentry ended",
                &[
                    ("pid", Value::Int(i64::from(child))),
                    ("code", Value::Int(i64::from(code))),
                ],
            );
            code
        }
        None => 1,
    };
    exit(code)
}

/// All 64 capabilities out of the bounding set, `CAP_KILL` alone effective and permitted, and the
/// waiter's filter.
fn confine() -> Result<(), String> {
    for cap in 0..64u64 {
        match sys::prctl(libc::PR_CAPBSET_DROP, cap, 0) {
            Ok(_) => {}
            Err(e) if e.0 == libc::EINVAL => {}
            Err(e) => return Err(format!("PR_CAPBSET_DROP: {e}")),
        }
    }
    capset(WAITER_CAPS, WAITER_CAPS, 0).map_err(|e| format!("capset: {e}"))?;
    let program = waiter_filter().map_err(|e| format!("filter: {e:?}"))?;
    super::seccomp::install(&program, 0).map_err(|e| format!("seccomp: {e}"))
}

#[allow(unsafe_code)]
fn wait(child: i32) -> Option<i32> {
    let mut status = 0i32;
    loop {
        // SAFETY: the call writes the status into `status`, borrowed mutably for the call.
        let r = unsafe {
            call(
                libc::SYS_wait4,
                args(&[child as u64, &mut status as *mut i32 as u64, 0, 0]),
            )
        };
        match r {
            Ok(_) => return Some(status),
            Err(e) if e.0 == libc::EINTR => {}
            Err(_) => return None,
        }
    }
}

fn end(child: i32, code: i32) -> ! {
    let _ = plain(libc::SYS_kill, args(&[child as u64, libc::SIGKILL as u64]));
    exit(code)
}

/// `_exit`: no handler of the C library runs.
#[allow(unsafe_code)]
pub fn exit(code: i32) -> ! {
    // SAFETY: `_exit` ends the process at once and runs nothing of this process.
    unsafe { libc::_exit(code) }
}
