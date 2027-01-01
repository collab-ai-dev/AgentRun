//! The last look at the sessions of a sandbox that is to pause because nobody uses it.
//!
//! The node hears of sessions from the beats of the process that opens them, up to a second late,
//! and a guest may prepare for its capture for longer. So that process is asked once more right
//! before the row says `pausing`, and has each new session wait from its answer on: until the
//! sandbox is paused, which the session then wakes, or runs on.

use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::SandboxId;
use agentrun_vmm_driver::Driver;

use crate::engine::Core;
use crate::entry::pause::PauseRun;
use crate::error::{NotCapturableSnafu, Result, UsedAgainSnafu};
use crate::subsystems::{IdleHold, SessionActivity};

/// How long the pause of an idle sandbox waits for the answer.
const ANSWER_WAIT: Duration = Duration::from_secs(1);

/// The hold of a sandbox's new sessions. Dropped, it lets them go on to the guest, which runs.
pub(crate) struct Held {
    sessions: Arc<dyn SessionActivity>,
    sandbox: SandboxId,
    /// Whether the row says that the sandbox pauses: what its row says next ends the hold.
    pauses: bool,
}

impl Held {
    /// The row says `pausing`.
    pub(crate) fn pauses(mut self) {
        self.pauses = true;
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if !self.pauses {
            self.sessions.state_again(self.sandbox);
        }
    }
}

/// Holds the new sessions of `sandbox` where `run` pauses it because nobody uses it; an error
/// where somebody does by now, or where nobody says so in time. Nothing for any other pause.
pub(crate) fn hold<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    run: &PauseRun,
) -> Result<Option<Held>> {
    let Some(unused_since) = run.unused_since_ms else {
        return Ok(None);
    };
    let sessions = Arc::clone(&core.sessions);
    let answer = sessions.hold_if_idle(sandbox, ANSWER_WAIT);
    let closed = sessions.last_session_close_ms(sandbox).unwrap_or(0);
    // Whatever the answer, one that comes late has it held.
    let held = Held {
        sessions,
        sandbox,
        pauses: false,
    };
    match answer {
        // A session may have opened and closed since.
        IdleHold::Held if closed == unused_since => Ok(Some(held)),
        IdleHold::Held | IdleHold::InUse => UsedAgainSnafu { sandbox }.fail(),
        IdleHold::Unanswered => NotCapturableSnafu {
            sandbox,
            reason: "the network process does not say whether anybody uses it",
        }
        .fail(),
    }
}

#[cfg(test)]
#[path = "idle_hold.test.rs"]
mod tests;
