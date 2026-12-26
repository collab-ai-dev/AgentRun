//! The tasks of a background loop that steps sandboxes' rows: the loop is woken with names,
//! claims each sandbox once, and hands it to a thread of its class, whose end wakes the loop
//! again. A sandbox whose step failed rests a moment instead of being due at once.

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_identity::SandboxId;
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;

use crate::engine::Wake;

/// What a loop knows of a sandbox beside its row.
#[derive(Clone, Copy, Debug)]
enum Claim<C> {
    /// A thread steps it. `named` where it was named meanwhile: it is stepped once more.
    Stepping { class: C, named: bool },
    /// It could not be stepped: it is let be until then.
    Resting { until: Instant },
}

/// What a claim of a sandbox found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Claimed {
    /// The sandbox is the caller's to step.
    Taken,
    /// A thread steps it already.
    Stepping,
    /// It rests, or no thread of its class is free.
    Later,
}

/// A loop's wake-up, and the sandboxes it has given out, by class.
#[derive(Debug)]
pub(crate) struct Tasks<C> {
    /// Names the sandboxes that have work.
    pub(crate) wake: Arc<Wake<SandboxId>>,
    claims: Mutex<AHashMap<SandboxId, Claim<C>>>,
}

impl<C: Copy + PartialEq> Tasks<C> {
    /// Nothing given out.
    pub(crate) fn new() -> Self {
        Tasks {
            wake: Arc::new(Wake::new()),
            claims: Mutex::new(AHashMap::new()),
        }
    }

    /// Takes `sandbox` for a step of `class`, of which at most `most` run at once. `named` where
    /// an event named it: a step that runs is then followed by another.
    pub(crate) fn claim(&self, sandbox: SandboxId, class: C, most: usize, named: bool) -> Claimed {
        let mut claims = self.claims.lock();
        match claims.get_mut(&sandbox) {
            Some(Claim::Stepping { named: again, .. }) => {
                *again |= named;
                return Claimed::Stepping;
            }
            Some(Claim::Resting { until }) if *until > Instant::now() => return Claimed::Later,
            Some(Claim::Resting { .. }) | None => {}
        }
        let stepping = claims
            .values()
            .filter(|claim| matches!(claim, Claim::Stepping { class: of, .. } if *of == class))
            .count();
        if stepping >= most {
            return Claimed::Later;
        }
        claims.insert(
            sandbox,
            Claim::Stepping {
                class,
                named: false,
            },
        );
        Claimed::Taken
    }

    /// The sandboxes that threads step. A loop asks before it reads the rows: the row of one of
    /// them may be read from before the end of its step, and be acted on after it.
    pub(crate) fn stepping(&self) -> AHashSet<SandboxId> {
        let claims = self.claims.lock();
        let stepping = claims
            .iter()
            .filter(|(_, claim)| matches!(claim, Claim::Stepping { .. }));
        stepping.map(|(sandbox, _)| *sandbox).collect()
    }

    /// Whether a thread steps `sandbox`. `named` where an event named it: that step is then
    /// followed by another. It is asked and told at once and takes nothing: a step that ended
    /// between a question and a claim would leave a claim that no thread works on, and the
    /// sandbox would never be stepped again.
    pub(crate) fn steps(&self, sandbox: &SandboxId, named: bool) -> bool {
        match self.claims.lock().get_mut(sandbox) {
            Some(Claim::Stepping { named: again, .. }) => {
                *again |= named;
                true
            }
            Some(Claim::Resting { .. }) | None => false,
        }
    }

    /// Ends the step of `sandbox`: named again where work came meanwhile or `again`, else left
    /// to its row's time, or to rest for `rest`.
    pub(crate) fn stepped(&self, sandbox: SandboxId, again: bool, rest: Option<Duration>) {
        let named = {
            let mut claims = self.claims.lock();
            let claim = match rest {
                Some(rest) => claims.insert(
                    sandbox,
                    Claim::Resting {
                        until: Instant::now() + rest,
                    },
                ),
                None => claims.remove(&sandbox),
            };
            matches!(claim, Some(Claim::Stepping { named: true, .. }))
        };
        if named || again {
            self.wake.notify(sandbox);
        } else {
            self.wake.nudge();
        }
    }

    /// The sandboxes given out or resting, and the time until the first rest ends; a rest that
    /// is over is forgotten.
    pub(crate) fn held(&self) -> (usize, Option<Duration>) {
        let now = Instant::now();
        let mut claims = self.claims.lock();
        claims.retain(|_, claim| !matches!(claim, Claim::Resting { until } if *until <= now));
        let rest = claims
            .values()
            .filter_map(|claim| match claim {
                Claim::Resting { until } => Some(until.saturating_duration_since(now)),
                Claim::Stepping { .. } => None,
            })
            .min();
        (claims.len(), rest)
    }
}

/// A step under way: gives its sandbox back when dropped, whatever ended it. It rests unless the
/// step says otherwise.
#[derive(Debug)]
pub(crate) struct Step<'a, C: Copy + PartialEq> {
    pub(crate) tasks: &'a Tasks<C>,
    pub(crate) sandbox: SandboxId,
    /// More of it is due at once.
    pub(crate) again: bool,
    /// How long it is let be.
    pub(crate) rest: Option<Duration>,
}

impl<C: Copy + PartialEq> Drop for Step<'_, C> {
    fn drop(&mut self) {
        self.tasks.stepped(self.sandbox, self.again, self.rest);
    }
}

/// The threads of a loop's steps. Dropping it waits for each.
#[derive(Debug, Default)]
pub(crate) struct Threads(Vec<JoinHandle<()>>);

impl Threads {
    /// Runs `step` on a thread named `name`; answers whether it started.
    pub(crate) fn run(&mut self, name: &str, step: impl FnOnce() + Send + 'static) -> bool {
        self.0.retain(|step| !step.is_finished());
        match std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(step)
        {
            Ok(step) => {
                self.0.push(step);
                true
            }
            Err(error) => {
                tracing::warn!(name, %error, "a step's thread did not start");
                false
            }
        }
    }
}

impl Drop for Threads {
    fn drop(&mut self) {
        for step in self.0.drain(..) {
            if step.join().is_err() {
                tracing::error!("a background step panicked");
            }
        }
    }
}

#[cfg(test)]
#[path = "tasks.test.rs"]
mod tests;
