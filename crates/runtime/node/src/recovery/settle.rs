//! The settling of adopted guests: each is asked whether it is usable, for an adoption proves
//! the process and not the guest.
//!
//! The guests wait in one queue, and a few workers ask one after the other, each ask within its
//! own bound. No guest waits for a silent one: the node serves once every guest was asked once,
//! or at its deadline even where an ask hangs. A guest that did not answer stays gated on its
//! own clock ([`crate::engine::RecoveryGate`]) and is asked again when that is due, for as long
//! as it takes; only an answer that proves it unusable quarantines it.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::{OperationId, SandboxId};
use agentrun_node_store::{NodeState, WriterUse};
use agentrun_vmm_driver::Driver;
use agentrun_vmm_ir::VmSpec;
use parking_lot::{Condvar, Mutex};

use crate::engine::{Access, Core, Engine, FenceReason, GateState, Phase};
use crate::guest_settings::{GuestSettings, RunStart};
use crate::metrics::METRICS;
use crate::progress::RECOVERY;
use crate::service_guest::BindFor;
use crate::subsystems::{CancelFlag, GuestError, GuestHello, GuestTarget};

/// What the settling phase found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettleReport {
    /// Guests that answered.
    pub answered: usize,
    /// Guests that disqualified themselves: quarantined.
    pub disqualified: usize,
    /// Guests still unanswered: they stay gated and are asked again.
    pub unanswered: usize,
}

/// The guests one pass asks.
struct Asks {
    left: Mutex<Left>,
    /// An ask ended.
    ended: Condvar,
}

struct Left {
    waiting: VecDeque<GuestTarget>,
    /// The guests of the pass that no answer or silence is known of yet.
    open: usize,
    report: SettleReport,
}

impl<D: Driver + 'static> Engine<D> {
    /// The settling phase: every adopted guest is asked once, and the node serves as soon as each
    /// was, or `within` passed. The guests that are not asked by then are asked beside the serving.
    pub fn settle(&self, within: Duration) -> SettleReport {
        let core = &self.core;
        core.progress.moved(RECOVERY, "ask the guests");
        let now = Instant::now();
        let gated = core.gate.due(GateState::Unsettled, now);
        let report = self.ask_guests(gated, now + within);
        core.progress.ended(RECOVERY);
        if core.check_alive().is_ok() {
            *core.phase.lock() = Phase::Serving;
            core.fence.clear(FenceReason::Recovering);
        }
        report
    }

    /// One settling pass: each gated guest that is due is asked once. An answer opens its gate; a
    /// guest that disqualified itself is quarantined. It answers at `until` at the latest.
    pub fn settle_pass(&self, until: Instant) -> SettleReport {
        self.settle_pass_at(Instant::now(), until)
    }

    /// [`Engine::settle_pass`] over what is due at `now`.
    pub(crate) fn settle_pass_at(&self, now: Instant, until: Instant) -> SettleReport {
        let due = self.core.gate.due(GateState::Unsettled, now);
        self.ask_guests(due, until)
    }

    /// Asks each guest of `gated` once, and answers when each answered, was silent for its bound
    /// or `until` passed. An ask under way then goes on.
    pub(crate) fn ask_guests(&self, gated: Vec<SandboxId>, until: Instant) -> SettleReport {
        let core = &self.core;
        let mut waiting = VecDeque::new();
        for sandbox in gated {
            if !(core.gate).begin_try(&sandbox, GateState::Unsettled, Instant::now()) {
                continue;
            }
            let target = core.row(&sandbox).and_then(|entry| {
                let (backend, generation) = core.live.filed(&sandbox)?;
                core.target(&entry, backend, generation)
            });
            match target {
                Some(target) => waiting.push_back(target),
                None => {
                    core.gate.settled(&sandbox, GateState::Unsettled);
                }
            }
        }
        let open = waiting.len();
        if open == 0 {
            return SettleReport::default();
        }
        let asks = Arc::new(Asks {
            left: Mutex::new(Left {
                waiting,
                open,
                report: SettleReport::default(),
            }),
            ended: Condvar::new(),
        });
        let mut started = 0;
        for _ in 0..core.settings.settle_concurrency.clamp(1, open) {
            let (engine, asks) = (self.clone(), Arc::clone(&asks));
            let worker = std::thread::Builder::new()
                .name("engine-ask".to_owned())
                .spawn(move || engine.ask_each(&asks));
            match worker {
                Ok(_) => started += 1,
                Err(error) => {
                    tracing::warn!(%error, "a thread that asks guests did not start");
                    break;
                }
            }
        }
        if started == 0 {
            self.ask_each(&asks);
        }
        let mut left = asks.left.lock();
        while left.open > 0 {
            if asks.ended.wait_until(&mut left, until).timed_out() {
                break;
            }
        }
        let mut report = left.report;
        report.unanswered += left.open;
        report
    }

    /// A worker of a pass: asks the next guest until none waits.
    fn ask_each(&self, asks: &Asks) {
        let core = &self.core;
        loop {
            let next = asks.left.lock().waiting.pop_front();
            let Some(target) = next else {
                return;
            };
            let sandbox = target.sandbox_id;
            // A guest whose VMM is gone answers nobody: its exit ends the ask, not the bound.
            let exit = core
                .live
                .with(&sandbox, |live| core.driver.when_ended(&live.vm));
            let description = core.live.with(&sandbox, |live| {
                crate::entry::disk_pause::vm_description(core, &live.vm)
            });
            // The interval in force reaches a guest that ran on; what its sandbox asked it keeps.
            let settings = match &description {
                Some(Ok(description)) => adopted_settings(core, description.spec()),
                _ => GuestSettings::default(),
            };
            let waiting = match exit {
                Some(exit) => CancelFlag::new().or_exit(exit),
                None => CancelFlag::new(),
            };
            // Each of the two exchanges has the bound of one probe.
            let until = || Instant::now() + core.settings.agent_probe_check_bound;
            // A service that lost the binding of its run started again: the run is gone.
            let held = match &description {
                Some(Ok(description)) => {
                    let spec = description.spec();
                    core.bind_service(spec, &target, BindFor::Adopt, until(), &waiting)
                }
                _ => Ok(None),
            };
            let answer = held.and_then(|_| {
                core.guest
                    // The node gated this guest when it started it.
                    .wait_ready(
                        &target,
                        GuestHello {
                            restore: None,
                            settings,
                        },
                        &agentrun_guest_wire::ReadyExpectation::default(),
                        until(),
                        &waiting,
                    )
            });
            let mut one = SettleReport::default();
            match answer {
                Ok(_) => {
                    // An application that prepared for a capture of the process before this one.
                    // Before the gate opens, behind which another capture may wait.
                    if let Some(operation) = core.counterparts.take_owed(&sandbox) {
                        crate::entry::pause::goes_on(core, &target, operation);
                    }
                    core.gate.settled(&sandbox, GateState::Unsettled);
                    one.answered = 1;
                }
                Err(GuestError::Disqualified { reason }) => {
                    one.disqualified = 1;
                    self.disqualify(sandbox, &reason);
                }
                Err(error) => {
                    one.unanswered = 1;
                    let (state, now) = (GateState::Unsettled, Instant::now());
                    let why = error.to_string();
                    if let Some(wait) = core.gate.put_off(sandbox, state, now, why) {
                        tracing::info!(%sandbox, ?wait, %error, "an adopted guest does not answer; it is asked again");
                    }
                }
            }
            let mut left = asks.left.lock();
            left.open -= 1;
            left.report.answered += one.answered;
            left.report.disqualified += one.disqualified;
            left.report.unanswered += one.unanswered;
            drop(left);
            asks.ended.notify_all();
        }
    }

    fn disqualify(&self, sandbox: SandboxId, reason: &str) {
        let core = &self.core;
        let Ok(_lock) = core.lock(sandbox, Access::Recovery) else {
            return;
        };
        // Another call may have ended or replaced the run meanwhile.
        if core.gate.state(&sandbox) != Some(GateState::Unsettled) {
            return;
        }
        let Some(entry) = core.row(&sandbox) else {
            core.gate.open(&sandbox);
            return;
        };
        tracing::error!(%sandbox, reason, "a guest disqualified itself: quarantined");
        let mut draft = entry.to_draft();
        draft.state = NodeState::Quarantined;
        draft.updated_at_ms = core.now_ms();
        draft.record.end_reason = Some(format!("guest disqualified: {reason}"));
        let quarantined = core.commit(
            &OperationId::new_create(),
            WriterUse::Step,
            sandbox,
            Some(draft),
            &[],
            None,
        );
        match quarantined {
            Ok(_) => core.gate.open(&sandbox),
            // It stays gated: its guest is asked again, and answers the same.
            Err(error) => {
                let why = format!("its guest disqualified itself: {reason}");
                let (state, now) = (GateState::Unsettled, Instant::now());
                core.gate.put_off(sandbox, state, now, why);
                tracing::error!(%sandbox, %error, "a disqualified guest's row was not quarantined; it is asked again");
            }
        }
    }

    /// States how many sandboxes wait for an answer since the restart, by what of.
    pub(crate) fn note_gated(&self) {
        let gauge = |state| i64::try_from(self.core.gate.count(state)).unwrap_or(i64::MAX);
        METRICS.sandboxes_unheld.set(gauge(GateState::Unheld));
        METRICS.sandboxes_unsettled.set(gauge(GateState::Unsettled));
        METRICS
            .sandboxes_unfinished
            .set(gauge(GateState::Unfinished));
    }
}

/// What the settling pass says to a guest that ran on: the interval in force. Its idle caches
/// stay as its sandbox asked, so nothing is said of them; a guest whose description does not
/// read is told nothing.
fn adopted_settings<D: Driver + 'static>(core: &Core<D>, spec: &VmSpec) -> GuestSettings {
    let every = core.settings.trim_free_lists_secs;
    GuestSettings::of_start(RunStart::Boot, spec, every, None).unwrap_or_default()
}

#[cfg(test)]
#[path = "settle.test.rs"]
mod tests;
