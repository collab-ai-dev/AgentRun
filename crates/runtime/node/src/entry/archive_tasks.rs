//! Who steps the archives, and when.
//!
//! One loop owns every archive of the node. It sleeps until the earliest one is due, at most
//! [`LOOK`], and is woken by what makes work for it: a seal, the end of a publication, an
//! archive brought forward, the end of a sandbox and the end of a step. Each archive that has
//! work is stepped on a thread of its own, so one whose call to the control store hangs holds up
//! no other; a handoff, whose guest is stopped for every wait, has threads nothing else takes.
//! An idle node has none.

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_identity::SandboxId;
use agentrun_node_store::{ArchiveClass, ArchiveRow};
use agentrun_vmm_driver::Driver;
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;

use crate::engine::{Engine, Wake};
use crate::entry::archive::{ArchiveReport, Driven, PASS};
use crate::entry::handoff::HandoffFailure;
use crate::metrics::{ArchiveWake, METRICS};

/// The longest the loop sleeps, and the longest an archive waits for the end of its publication
/// before it looks for itself. No work waits for it: each piece of work wakes the loop.
pub(crate) const LOOK: Duration = Duration::from_secs(60);

/// How long an archive rests that is due and could not be stepped, or whose step failed.
const REST: Duration = Duration::from_secs(1);

/// How long a step waits for its sandbox's lock: the seal that named the sandbox holds it for a
/// moment still.
const LOCK_WAIT: Duration = Duration::from_secs(2);

/// The threads of a class: the moves of an evacuation for the handoffs, and few for the
/// archives nobody waits for, which a control store that hangs must not multiply.
const fn threads(class: ArchiveClass) -> usize {
    match class {
        ArchiveClass::Handoff => 16,
        ArchiveClass::Archive => 4,
    }
}

/// What the loop knows of an archive beside its row.
#[derive(Clone, Copy, Debug)]
enum Claim {
    /// A thread steps it. `named` where it was named meanwhile: it is stepped once more.
    Stepping { class: ArchiveClass, named: bool },
    /// It could not be stepped: it is let be until then.
    Resting { until: Instant },
}

/// What a claim of an archive found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Claimed {
    /// The archive is the caller's to step.
    Taken,
    /// A thread steps it already.
    Stepping,
    /// It rests, or no thread of its class is free.
    Later,
}

/// The archives' loop: its wake-up, and which archives are being stepped.
#[derive(Debug)]
pub(crate) struct ArchiveTasks {
    /// Names the sandboxes whose archive has work.
    pub(crate) wake: Arc<Wake<SandboxId>>,
    claims: Mutex<AHashMap<SandboxId, Claim>>,
}

impl ArchiveTasks {
    pub(crate) fn new() -> Self {
        ArchiveTasks {
            wake: Arc::new(Wake::new()),
            claims: Mutex::new(AHashMap::new()),
        }
    }

    /// Tells the loop of an archive row just written: its sandbox where it is due, and else
    /// only that the next due time may have come nearer.
    pub(crate) fn sealed(&self, row: &ArchiveRow, now_ms: i64) {
        if row.next_at_ms <= now_ms {
            self.wake.notify(row.sandbox_id);
        } else {
            self.wake.nudge();
        }
    }

    fn claim(&self, sandbox: SandboxId, class: ArchiveClass, named: bool) -> Claimed {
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
        if stepping >= threads(class) {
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

    /// Ends the step of `sandbox`: named again where work came meanwhile or `again`, else left
    /// to its row's time, or to rest for `rest`.
    fn stepped(&self, sandbox: SandboxId, again: bool, rest: Option<Duration>) {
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

    /// The archives claimed, and the time until the first that rests is over with it; a rest
    /// that is over is forgotten.
    fn held(&self) -> (usize, Option<Duration>) {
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

/// Gives a step's claim back, whatever ended the step.
struct Step<'a> {
    tasks: &'a ArchiveTasks,
    sandbox: SandboxId,
    again: bool,
    rest: Option<Duration>,
}

impl Drop for Step<'_> {
    fn drop(&mut self) {
        self.tasks.stepped(self.sandbox, self.again, self.rest);
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The archives' loop, until its wake-up is closed; every step under way ends first.
    pub(crate) fn serve_archives(&self) {
        let tasks = &self.core.archive_tasks;
        let mut running: Vec<JoinHandle<()>> = Vec::new();
        let mut period = Duration::ZERO;
        while let Some(woken) = tasks.wake.wait(period) {
            let by = if woken.by_event {
                ArchiveWake::Event
            } else {
                ArchiveWake::Timer
            };
            METRICS.archive_wakes_total.with(by).inc();
            running.retain(|step| !step.is_finished());
            period = self.dispatch_archives(woken.names, &mut running);
        }
        for step in running {
            if step.join().is_err() {
                tracing::error!("an archive's step panicked");
            }
        }
    }

    /// Hands each archive with work to a thread, handoffs first; answers how long the loop may
    /// sleep.
    fn dispatch_archives(
        &self,
        names: AHashSet<SandboxId>,
        running: &mut Vec<JoinHandle<()>>,
    ) -> Duration {
        let core = &self.core;
        let tasks = &core.archive_tasks;
        let (held, _) = tasks.held();
        let now = core.now_ms();
        let read = if core.check_alive().is_err() || core.gate.in_inventory() {
            None
        } else {
            core.store
                .node()
                .read(|view| {
                    let mut named = Vec::new();
                    for sandbox in &names {
                        named.extend(view.archive(sandbox)?);
                    }
                    named.sort_by_key(|row| (row.class, row.next_at_ms));
                    // Rows that are being stepped stay due while they are: they must not fill
                    // the page of the others.
                    let mut due = Vec::new();
                    for class in ArchiveClass::ALL {
                        due.extend(view.archives_due(class, now, PASS + held)?);
                    }
                    Ok((named, due, view.next_archive_due(now)?))
                })
                .inspect_err(|error| tracing::warn!(%error, "the archives do not read"))
                .ok()
        };
        let Some((named, due, next)) = read else {
            for name in names {
                tasks.wake.keep(name);
            }
            return REST;
        };
        let rows = (named.into_iter().map(|row| (row, true)))
            .chain(due.into_iter().map(|row| (row, false)));
        for (row, is_named) in rows {
            let sandbox = row.sandbox_id;
            match tasks.claim(sandbox, row.class, is_named) {
                Claimed::Taken => {}
                Claimed::Stepping => continue,
                Claimed::Later => {
                    // The end of a step, or of its rest, looks at it again.
                    if is_named {
                        tasks.wake.keep(sandbox);
                    }
                    continue;
                }
            }
            let engine = self.clone();
            let spawned = std::thread::Builder::new()
                .name("engine-archive".to_owned())
                .spawn(move || engine.step_one_archive(sandbox));
            match spawned {
                Ok(step) => running.push(step),
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "an archive's step did not start");
                    tasks.stepped(sandbox, false, Some(REST));
                    break;
                }
            }
        }
        let until = next.map_or(LOOK, |next| {
            Duration::from_millis(u64::try_from(next.saturating_sub(now)).unwrap_or(0))
        });
        let (_, rest) = tasks.held();
        until.min(LOOK).min(rest.unwrap_or(LOOK))
    }

    /// Names every archive to the loop: what ended while the process was away named none.
    pub(crate) fn name_archives(&self) {
        match self.core.store.node().read(|view| view.archives()) {
            Ok(rows) => {
                for row in rows {
                    self.core.archive_tasks.wake.notify(row.sandbox_id);
                }
            }
            Err(error) => tracing::warn!(%error, "the archives do not read"),
        }
    }

    /// One claimed archive's turn, under its sandbox's lock.
    fn step_one_archive(&self, sandbox: SandboxId) {
        let core = &self.core;
        let mut step = Step {
            tasks: &core.archive_tasks,
            sandbox,
            again: false,
            rest: Some(REST),
        };
        let driven = {
            let Some(_lock) = core.locks.acquire_within(sandbox, LOCK_WAIT) else {
                return;
            };
            self.drive_archive(&sandbox, &mut ArchiveReport::default())
        };
        match driven {
            Ok(Driven::Rests) => step.rest = None,
            Ok(Driven::Again) => (step.again, step.rest) = (true, None),
            Ok(Driven::Paced) => {}
            Ok(Driven::Owed(attempt, reason)) => {
                step.rest = None;
                self.settle_rollback(&attempt, reason);
            }
            Err(error) => tracing::warn!(%sandbox, %error, "an archive's step failed"),
        }
    }

    /// A rolled-back running handoff whose VM a restart ended restores its checkpoint, under the
    /// lock the resume takes, and then tells the migration.
    pub(crate) fn settle_rollback(
        &self,
        attempt: &crate::subsystems::ArchiveAttempt,
        reason: &'static str,
    ) {
        let outcome = self.restore_after_rollback(attempt.sandbox);
        self.tell_handoff(attempt, HandoffFailure { reason, outcome });
    }
}

#[cfg(test)]
#[path = "archive_tasks.test.rs"]
mod tests;
