//! What a create may take: how long its caller waits at most, by what its start is known to need,
//! and how much of the wait each part may use.
//!
//! The cell's wait budget covers finding a node and starting a guest. A start that runs an
//! application, a hook or a restart needs more, and says how much: the ceiling of a create's wait
//! is the budget and that. A caller that asks for more is given the ceiling, since it cannot know
//! the readiness timeout of a template it did not write.

use std::time::Duration;

use agentrun_internal_api::models as internal;

/// What the guest agent's grace and the exchange add to a synchronous hook's own timeout.
const HOOK_GRACE: Duration = Duration::from_secs(10);

/// What the grace of killed processes, the end of their output and the exchange add to a restart's
/// own stop and readiness timeouts.
const RESTART_GRACE: Duration = Duration::from_secs(20);

/// The longest application restart a node runs.
const RESTART_MAX: Duration = Duration::from_millis(1_860_000);

/// How long a plain take may take at most: stock that does not answer at once is worth less than a
/// start.
pub(super) const TAKE_WAIT_MAX: Duration = Duration::from_secs(3);

/// The application a start declares: the template's own.
pub(super) fn application_of(start: &internal::NodeStart) -> Option<&internal::TemplateStart> {
    match start {
        internal::NodeStart::NodeBootConfigured(s) => s.application.as_ref(),
        internal::NodeStart::NodeBootRegistered(s) => s.application.as_ref(),
        internal::NodeStart::NodeRestoreStartupLocal(s) => s.application.as_ref(),
        internal::NodeStart::NodeRestoreStartupRegistered(s) => s.application.as_ref(),
        internal::NodeStart::NodeRestoreSnapshotConfigured(s) => s.application.as_ref(),
        internal::NodeStart::NodeRestoreSnapshotRegistered(s) => s.application.as_ref(),
    }
}

/// Whether a start boots its template.
pub(super) fn boots(start: &internal::NodeStart) -> bool {
    matches!(
        start,
        internal::NodeStart::NodeBootConfigured(_) | internal::NodeStart::NodeBootRegistered(_)
    )
}

/// The time a synchronous `after_restore` hook may add to a restore; none where the application
/// declares none.
pub(super) fn hook_time(application: Option<&internal::TemplateStart>) -> Duration {
    application
        .and_then(|application| application.hooks.as_ref())
        .and_then(|hooks| hooks.after_restore.as_ref())
        .filter(|hook| hook.mode == internal::TemplateHookMode::Sync)
        .map_or(Duration::ZERO, |hook| {
            Duration::from_millis(u64::from(hook.timeout_ms)).saturating_add(HOOK_GRACE)
        })
}

/// The time the readiness check of a declared application may take.
pub(super) fn readiness_time(application: Option<&internal::TemplateStart>) -> Duration {
    application.map_or(Duration::ZERO, |application| {
        Duration::from_secs(u64::from(application.readiness.timeout_secs))
    })
}

/// What the startup build of a version with `application` may take: the cell's wait budget
/// `ceiling`, and the readiness of its application. Nobody waits for a build, so it has what any
/// boot of the version may take.
pub(super) fn build_time(
    ceiling: Duration,
    application: Option<&internal::TemplateStart>,
) -> Duration {
    ceiling.saturating_add(readiness_time(application))
}

/// What the first calls of `application` add to the lifetime of a startup build: its readiness
/// check and the commands it names for the build, each once in the build's guest and once more in
/// the one that records what they read; and its `before_checkpoint` hook, which only the first
/// runs.
pub(crate) fn build_calls(application: Option<&internal::TemplateStart>) -> Duration {
    let prime = application
        .and_then(|application| application.prime.as_ref())
        .into_iter()
        .flatten()
        .map(|command| Duration::from_millis(u64::from(command.timeout_ms)))
        .fold(Duration::ZERO, Duration::saturating_add);
    let hook = application
        .and_then(|application| application.hooks.as_ref())
        .and_then(|hooks| hooks.before_checkpoint.as_ref())
        .map_or(Duration::ZERO, |hook| {
            Duration::from_millis(u64::from(hook.timeout_ms))
        });
    readiness_time(application)
        .saturating_add(prime)
        .saturating_mul(2)
        .saturating_add(hook)
}

/// The time an application's restart may take: its stop, its start and its readiness.
fn restart_time(application: &internal::TemplateStart) -> Duration {
    let stop = application.stop.as_ref().map_or(Duration::ZERO, |stop| {
        Duration::from_millis(stop.timeout_ms)
    });
    readiness_time(Some(application))
        .saturating_add(stop)
        .saturating_add(RESTART_GRACE)
        .min(RESTART_MAX)
}

/// What `start` is known to need beyond the cell's wait budget: a boot, its application's
/// readiness; a restore, its synchronous `after_restore` hook, and with `restart` the restart of
/// its application. A start that declares no application needs nothing.
pub(super) fn start_allowance(start: &internal::NodeStart, restart: bool) -> Duration {
    allowance(application_of(start), boots(start), restart)
}

fn allowance(
    application: Option<&internal::TemplateStart>,
    boots: bool,
    restart: bool,
) -> Duration {
    if boots {
        return readiness_time(application);
    }
    let restarted = match application {
        Some(application) if restart => restart_time(application),
        _ => Duration::ZERO,
    };
    hook_time(application).saturating_add(restarted)
}

/// How long the take of a create that still waits `left` may take. A plain take does almost
/// nothing, and has a quarter of the wait and at most [`TAKE_WAIT_MAX`]; `hook` is what a
/// synchronous hook it runs may add. One that restarts the application does what the caller asked
/// for, and has all that is left.
pub(super) fn take_wait(left: Duration, hook: Duration, restart: bool) -> Duration {
    if restart {
        return left;
    }
    (left / 4).min(TAKE_WAIT_MAX).saturating_add(hook).min(left)
}

/// A create's clock: what it has spent of its caller's wait, counted from when its request
/// arrived.
#[derive(Clone, Copy, Debug)]
pub(super) struct Waited {
    began: tokio::time::Instant,
    total: Duration,
}

impl Waited {
    /// A wait of `total` that begins now.
    pub fn begin(total: Duration) -> Self {
        Waited {
            began: tokio::time::Instant::now(),
            total,
        }
    }

    /// The same wait, of `total` in all.
    pub fn of(self, total: Duration) -> Self {
        Waited { total, ..self }
    }

    /// The whole wait.
    pub fn total(&self) -> Duration {
        self.total
    }

    /// What is spent of it.
    pub fn spent(&self) -> Duration {
        self.began.elapsed()
    }

    /// What is left of it.
    pub fn left(&self) -> Duration {
        self.total.saturating_sub(self.spent())
    }

    /// What one read a create waits for may take: half of what is left. A dependency that does not
    /// answer costs half of the wait, and the other half still answers the caller in time, or
    /// places a create that needed no answer.
    pub fn share(&self) -> Duration {
        self.left() / 2
    }
}

/// A duration in whole milliseconds.
pub(super) fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
#[path = "wait.test.rs"]
mod tests;
