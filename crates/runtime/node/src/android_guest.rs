//! The wait for Android in a guest that booted.
//!
//! - The agent of an Android guest answers long before Android has booted. The start is over once
//!   the agent's check says that Android is up and has its network: a caller's first request, and a
//!   startup capture, then find an Android that takes calls.
//! - Only a boot waits. A guest that was restored, forked or resumed holds Android as it was
//!   captured, and an adopted one was waited for by its own start.
//! - The wait follows the opening of the run's egress. An Android without IPv4 is ready only after
//!   a router's advertisement, which the egress worker sends.
//! - Each check runs under a key of its own: the agent answers a key that it has seen with what it
//!   answered first.

use std::time::{Duration, Instant};

use agentrun_guest_wire::boot::AGENT_PATH;
use agentrun_identity::{SandboxId, Uuid};
use agentrun_vmm_driver::Driver;

use crate::engine::Core;
use crate::error::{EngineError, GuestNotReadySnafu};
use crate::restore::wait_failure;
use crate::subsystems::{CancelFlag, CommandEnd, GuestError, GuestTarget};

/// How long Android may take to boot once its agent answers.
pub(crate) const ANDROID_BOOT: Duration = Duration::from_secs(180);
/// How long one check looks in the guest: one command stands for many looks.
const CHECK_WINDOW: Duration = Duration::from_secs(10);
/// What a check may take beyond its window.
const CHECK_SLACK: Duration = Duration::from_secs(5);
/// The least time from one check to the next, where a check answers sooner than its window.
const CHECK_PACE: Duration = Duration::from_millis(250);

/// The check's exit codes.
const READY: i64 = 0;
const NOT_YET: i64 = 1;
const NEVER: i64 = 2;

/// The command that looks for `window` whether Android is ready.
fn check(window: Duration) -> Vec<String> {
    [
        AGENT_PATH,
        "--android-ready",
        "--for-ms",
        &window.as_millis().to_string(),
    ]
    .map(str::to_owned)
    .to_vec()
}

impl<D: Driver + 'static> Core<D> {
    /// Waits until Android is ready in the guest of `target`, which booted: for [`ANDROID_BOOT`],
    /// and no longer than until `deadline`. `waiting` is the start's flag, which the end of its VMM
    /// sets too.
    pub(crate) fn await_android(
        &self,
        target: &GuestTarget,
        deadline: Instant,
        waiting: &CancelFlag,
    ) -> Result<(), EngineError> {
        let sandbox: SandboxId = target.sandbox_id;
        let until = deadline.min(Instant::now() + ANDROID_BOOT);
        let not_ready = |reason: String| Err(GuestNotReadySnafu { sandbox, reason }.build());
        loop {
            if waiting.is_set() {
                return Err(wait_failure(sandbox, GuestError::Cancelled, waiting));
            }
            let began = Instant::now();
            let window = CHECK_WINDOW.min(until.saturating_duration_since(began));
            if window.is_zero() {
                return not_ready(format!(
                    "Android was not ready within {} s: its boot did not complete, or it set up no \
                     network",
                    ANDROID_BOOT.as_secs()
                ));
            }
            let key = format!("android-ready:{}", Uuid::now_v7());
            let ended = self
                .guest
                .run_command(target, &key, &check(window), window + CHECK_SLACK);
            match ended {
                Ok(CommandEnd::Exited {
                    exit_code: READY, ..
                }) => return Ok(()),
                Ok(
                    CommandEnd::Exited {
                        exit_code: NOT_YET, ..
                    }
                    | CommandEnd::TimedOut,
                ) => std::thread::sleep(CHECK_PACE.saturating_sub(began.elapsed())),
                Ok(CommandEnd::Exited {
                    exit_code: NEVER, ..
                }) => return not_ready("Android's init is not running in the guest".to_owned()),
                Ok(CommandEnd::Exited { exit_code, stderr }) => {
                    return not_ready(format!(
                        "the agent's check of Android failed with exit code {exit_code}: {}",
                        stderr.trim_end().escape_debug()
                    ));
                }
                Ok(CommandEnd::Refused { reason }) => {
                    return not_ready(format!("the agent refused the check of Android: {reason}"));
                }
                // The guest may be gone: then its VMM's end says why.
                Ok(CommandEnd::Unseen { reason }) => {
                    let error = GuestError::Unanswered {
                        reason: format!("the end of the check of Android was not seen: {reason}"),
                    };
                    return Err(wait_failure(sandbox, error, waiting));
                }
                Err(error) => return Err(wait_failure(sandbox, error, waiting)),
            }
        }
    }
}

#[cfg(test)]
#[path = "android_guest.test.rs"]
mod tests;
