//! Wake: a request for a paused sandbox whose resume mode is `memory_restore` asks the control
//! process to resume the run it found (`Resume`) and waits for the answer (`Resumed`).
//!
//! Every request that asks during one pause joins one flight, keyed by the sandbox and the
//! paused run, so the control process sees one ask; it runs the resume under an operation ID
//! derived from the same pair, so even asks of two flights join one idempotent resume. A flight
//! older than the wait bound is replaced, so an ask whose answer was lost is asked again.

use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_error::DataPlaneCode;
use agentrun_identity::{Run, SandboxId};
use agentrun_node_channel::net::v1 as wire;
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::control::ControlLink;
use crate::metrics::{METRICS, WakeLabel};
use crate::refusal::{Refusal, RefusalReason};
use crate::route::resumed_run;

/// How long a request waits for its resume's answer.
pub const WAKE_TIMEOUT: Duration = Duration::from_secs(60);

/// How a wake ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WakeOutcome {
    /// The control process resumed the sandbox, into this run where its answer names one.
    Resumed(Option<Run>),
    /// The resume failed: the request is answered with this refusal.
    Refused(Refusal),
}

#[derive(Debug)]
struct Flight {
    ask: u64,
    started: Instant,
    outcome: watch::Sender<Option<WakeOutcome>>,
}

#[derive(Debug, Default)]
struct Flights {
    by_run: AHashMap<(SandboxId, Run), Arc<Flight>>,
    by_ask: AHashMap<u64, (SandboxId, Run)>,
}

/// The wakes in flight.
#[derive(Debug)]
pub struct Wakes {
    flights: Mutex<Flights>,
    next_ask: AtomicU64,
    timeout: Duration,
}

impl Default for Wakes {
    fn default() -> Self {
        Wakes::new(WAKE_TIMEOUT)
    }
}

impl Wakes {
    /// No wake in flight; each request waits `timeout` for its answer.
    pub fn new(timeout: Duration) -> Self {
        Wakes {
            flights: Mutex::new(Flights::default()),
            next_ask: AtomicU64::new(1),
            timeout,
        }
    }

    /// The flights waiting for an answer.
    pub fn in_flight(&self) -> usize {
        self.flights.lock().by_run.len()
    }

    /// Wakes `sandbox`, paused on `run`: joins the flight of the pair or asks the control
    /// process, then waits for the answer.
    pub async fn wake(
        &self,
        link: &ControlLink,
        sandbox: SandboxId,
        run: Run,
    ) -> Result<Option<Run>, Refusal> {
        let mut outcome = {
            let mut flights = self.flights.lock();
            let now = Instant::now();
            let joined = flights
                .by_run
                .get(&(sandbox, run))
                .filter(|flight| now.duration_since(flight.started) < self.timeout)
                .map(|flight| flight.outcome.subscribe());
            match joined {
                Some(outcome) => outcome,
                None => {
                    let ask = self.next_ask.fetch_add(1, Ordering::Relaxed);
                    let (sender, outcome) = watch::channel(None);
                    if let Some(stale) = flights.by_run.insert(
                        (sandbox, run),
                        Arc::new(Flight {
                            ask,
                            started: now,
                            outcome: sender,
                        }),
                    ) {
                        flights.by_ask.remove(&stale.ask);
                    }
                    flights.by_ask.insert(ask, (sandbox, run));
                    let asked = link.send(wire::from_net::Message::Resume(wire::Resume {
                        ask,
                        sandbox_id: sandbox.to_string(),
                        paused_tenancy: run.tenancy.0,
                        paused_execution_id: run.execution.as_bytes().to_vec(),
                    }));
                    if !asked {
                        flights.by_run.remove(&(sandbox, run));
                        flights.by_ask.remove(&ask);
                        METRICS.wakes_total.with(WakeLabel::Unanswered).inc();
                        return Err(Refusal::unavailable(
                            RefusalReason::Guest,
                            "the control process cannot be asked to resume the sandbox",
                        ));
                    }
                    outcome
                }
            }
        };
        let answered = tokio::time::timeout(self.timeout, outcome.wait_for(Option::is_some)).await;
        let result = match answered {
            Ok(Ok(answer)) => answer.clone(),
            Ok(Err(_)) | Err(_) => None,
        };
        match result {
            Some(WakeOutcome::Resumed(run)) => Ok(run),
            Some(WakeOutcome::Refused(refusal)) => Err(refusal),
            None => {
                METRICS.wakes_total.with(WakeLabel::Unanswered).inc();
                Err(Refusal::unavailable(
                    RefusalReason::Guest,
                    "the sandbox's resume did not answer in time",
                ))
            }
        }
    }

    /// Ends the flight a `Resumed` answers. An answer to no flight is ignored.
    pub fn resumed(&self, answer: wire::Resumed) {
        let flight = {
            let mut flights = self.flights.lock();
            let Some(key) = flights.by_ask.remove(&answer.ask) else {
                return;
            };
            flights.by_run.remove(&key)
        };
        let Some(flight) = flight else { return };
        let outcome = match answer.outcome {
            Some(wire::resumed::Outcome::Resumed(to)) => {
                METRICS.wakes_total.with(WakeLabel::Resumed).inc();
                WakeOutcome::Resumed(resumed_run(&to))
            }
            Some(wire::resumed::Outcome::Refused(refused)) => {
                METRICS.wakes_total.with(WakeLabel::Refused).inc();
                WakeOutcome::Refused(refusal_of(&refused))
            }
            None => {
                METRICS.wakes_total.with(WakeLabel::Refused).inc();
                WakeOutcome::Refused(Refusal::unavailable(
                    RefusalReason::Guest,
                    "the control process answered the resume with no outcome",
                ))
            }
        };
        flight.outcome.send_replace(Some(outcome));
    }

    /// Ends every flight as unavailable: the management connection that would answer them is
    /// gone.
    pub fn abandon_all(&self) {
        let flights = std::mem::take(&mut *self.flights.lock());
        for (_, flight) in flights.by_run {
            flight
                .outcome
                .send_replace(Some(WakeOutcome::Refused(Refusal::unavailable(
                    RefusalReason::Guest,
                    "the control process's connection ended before the resume answered",
                ))));
        }
    }
}

/// The answer to a request whose resume the control process refused.
pub(crate) fn refusal_of(refused: &wire::ResumeRefused) -> Refusal {
    if refused.explicit_resume_required {
        return Refusal::code(
            DataPlaneCode::ExplicitResumeRequired,
            RefusalReason::State,
            "only an explicit resume resumes this sandbox",
        );
    }
    if let Some(ms) = refused.retry_after_ms {
        let secs = u32::try_from(ms.div_ceil(1_000)).unwrap_or(u32::MAX);
        return Refusal::unavailable(RefusalReason::Guest, "the sandbox's resume failed")
            .with_retry_after_secs(secs);
    }
    // A refusal that names a data-plane code is answered with it; any other is the owner's.
    match DataPlaneCode::from_str(refused.reason.trim()) {
        Ok(code) if !matches!(code, DataPlaneCode::InvalidIngressRequest) => {
            Refusal::code(code, RefusalReason::Guest, "the sandbox's resume failed")
        }
        _ => Refusal::unavailable(RefusalReason::Guest, "the sandbox's resume failed"),
    }
}

#[cfg(test)]
#[path = "wake.test.rs"]
mod tests;
