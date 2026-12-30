//! The callers: creates that arrive at their planned times whatever became of the ones before
//! them, and what each caller got.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use agentrun_cp_placement::delivered::Delivered;
use agentrun_cp_placement::engine::{CreateKind, PlaceRequest, Reason, Unplaceable};
use agentrun_identity::TenantId;
use agentrun_scheduling::{
    PlacementConstraints, ResourceMeaning, ResourceVector, UnixMs, Unplaced,
};
use parking_lot::Mutex;
use tokio::sync::Notify;

use crate::cell::Replica;
use crate::clock::CellClock;
use crate::draw::{Skewed, key, mix};
use crate::node::{operation, workload_of};
use crate::scenario::Scenario;

/// How a create ended for its caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ending {
    Ready,
    Failed,
    TimedOut,
}

/// One create's times and end: written by its caller alone.
#[derive(Debug, Default)]
pub(crate) struct Slot {
    /// In microseconds of load, plus one; 0 before it was submitted.
    submitted: AtomicU64,
    ended: AtomicU64,
    ending: AtomicU8,
    /// The time its submission held the caller's thread, in nanoseconds.
    door: AtomicU32,
}

/// What a caller got, and when.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Got {
    pub(crate) submitted_us: u64,
    pub(crate) ended_us: u64,
    pub(crate) ending: Ending,
    pub(crate) door_ns: u32,
}

impl Slot {
    pub(crate) fn submitted_us(&self) -> Option<u64> {
        self.submitted.load(Ordering::Acquire).checked_sub(1)
    }

    /// None while the caller waits, or where it was never answered.
    pub(crate) fn got(&self) -> Option<Got> {
        let ending = match self.ending.load(Ordering::Acquire) {
            1 => Ending::Ready,
            2 => Ending::Failed,
            3 => Ending::TimedOut,
            _ => return None,
        };
        Some(Got {
            submitted_us: self.submitted_us()?,
            ended_us: self.ended.load(Ordering::Acquire),
            ending,
            door_ns: self.door.load(Ordering::Relaxed),
        })
    }
}

/// The start of every create of one shape.
#[derive(Debug)]
struct Shape {
    request: ResourceVector,
    constraints: PlacementConstraints,
}

/// The load of a run.
pub(crate) struct Load {
    pub(crate) seed: u64,
    pub(crate) steady: u64,
    pub(crate) rate: f64,
    /// Where the arrivals stop, sent or not.
    pub(crate) stops_ms: Option<u64>,
    pub(crate) burst_at_ms: u64,
    pub(crate) deadline: Duration,
    pub(crate) workload_bytes: usize,
    pub(crate) scenario: Arc<Scenario>,
    pub(crate) tenants: Vec<TenantId>,
    skewed: Option<Skewed>,
    shapes: Vec<Shape>,
    meanings: Vec<ResourceMeaning>,
    pub(crate) slots: Vec<Slot>,
    /// Why creates were not ready, by the reason's name.
    pub(crate) reasons: Mutex<BTreeMap<String, u64>>,
    /// Callers that wait.
    open: AtomicU64,
    answered: Notify,
    pub(crate) loses_answers: bool,
    pub(crate) closed: bool,
}

/// What a load is made of.
pub(crate) struct LoadParts {
    pub(crate) args: crate::cli::CellArgs,
    pub(crate) scenario: Arc<Scenario>,
    pub(crate) steady: u64,
    pub(crate) tenants: Vec<TenantId>,
}

impl Load {
    pub(crate) fn new(parts: LoadParts) -> crate::error::Result<Self> {
        use crate::node::Broken;
        use agentrun_error::BoxError;
        use snafu::ResultExt;
        let LoadParts {
            args,
            scenario,
            steady,
            tenants,
        } = parts;
        let shapes = scenario
            .workloads
            .iter()
            .map(|load| {
                Ok(Shape {
                    request: load
                        .resources
                        .charge()
                        .to_resource_vector()
                        .map_err(BoxError::new)
                        .context(crate::error::PartSnafu {
                            what: "naming what a create asks",
                        })?,
                    constraints: PlacementConstraints {
                        required_capabilities: load.requires.iter().cloned().collect(),
                        ..PlacementConstraints::default()
                    },
                })
            })
            .collect::<crate::error::Result<Vec<_>>>()?;
        let meanings = agentrun_scheduling::standard_catalog()
            .and_then(|catalog| catalog.iter().map(|of| of.meaning()).collect())
            .map_err(BoxError::new)
            .context(crate::error::PartSnafu {
                what: "naming the resources",
            })?;
        Ok(Load {
            seed: args.seed,
            steady,
            rate: args.rate,
            stops_ms: args.duration_ms,
            burst_at_ms: args.burst_at_ms,
            deadline: Duration::from_millis(args.deadline_ms),
            workload_bytes: args.workload_bytes,
            scenario,
            skewed: (args.tenant_skew > 0.0).then(|| Skewed::new(tenants.len(), args.tenant_skew)),
            tenants,
            shapes,
            meanings,
            slots: (0..steady + args.burst).map(|_| Slot::default()).collect(),
            reasons: Mutex::default(),
            open: AtomicU64::new(0),
            answered: Notify::new(),
            loses_answers: args.broken == Some(Broken::LosesAnswers),
            closed: args.broken == Some(Broken::ClosedLoop),
        })
    }

    /// The tenant of a create.
    pub(crate) fn tenant(&self, index: u64) -> usize {
        match &self.skewed {
            Some(skewed) => skewed.draw(key(&[self.seed, 0x5445, index])),
            None => usize::try_from(index % self.tenants.len() as u64).unwrap_or_default(),
        }
    }

    /// When a create is to arrive, in microseconds of load.
    pub(crate) fn planned_us(&self, index: u64) -> u64 {
        if index >= self.steady {
            self.burst_at_ms * 1_000
        } else if self.rate == 0.0 {
            0
        } else {
            (index as f64 * 1e6 / self.rate) as u64
        }
    }

    /// Sends the creates `lane`, `lane + of`, … each at its time.
    pub(crate) async fn lane(
        self: Arc<Self>,
        lane: u64,
        of: u64,
        cell: Arc<[Replica]>,
        clock: Arc<CellClock>,
    ) {
        let mut index = lane;
        while index < self.steady {
            if !self.send(index, &cell, &clock).await {
                return;
            }
            index += of;
        }
    }

    /// Sends the burst.
    pub(crate) async fn burst(self: Arc<Self>, cell: Arc<[Replica]>, clock: Arc<CellClock>) {
        for index in self.steady..self.slots.len() as u64 {
            if !self.send(index, &cell, &clock).await {
                return;
            }
        }
    }

    /// Sends one create at its time; `false` once the arrivals stopped.
    async fn send(
        self: &Arc<Self>,
        index: u64,
        cell: &Arc<[Replica]>,
        clock: &Arc<CellClock>,
    ) -> bool {
        let planned = self.planned_us(index);
        let now = clock.load_us();
        if planned > now {
            // A timer ends on a whole millisecond: one of the last does not end past the arrivals.
            let last = self
                .stops_ms
                .map_or(u64::MAX, |stops| stops.saturating_sub(1));
            let at = planned.div_ceil(1_000).min(last);
            tokio::time::sleep_until(clock.load_at(at).await).await;
        }
        let now = clock.load_us();
        if self.stops_ms.is_some_and(|stops| now >= stops * 1_000) {
            return false;
        }
        let at = usize::try_from(mix(key(&[self.seed, 0x5250, index])) % cell.len() as u64);
        let Some(replica) = cell.get(at.unwrap_or_default()) else {
            return false;
        };
        let Some(slot) = usize::try_from(index)
            .ok()
            .and_then(|at| self.slots.get(at))
        else {
            return false;
        };
        slot.submitted.store(now + 1, Ordering::Release);
        self.open.fetch_add(1, Ordering::AcqRel);
        let caller = Arc::clone(self).call(index, replica.clone(), Arc::clone(clock));
        let caller = replica.runtime.spawn(caller);
        if self.closed {
            let _ = caller.await;
        }
        true
    }

    async fn call(self: Arc<Self>, index: u64, replica: Replica, clock: Arc<CellClock>) {
        let shape = &self.shapes[self.scenario.workload(self.seed, index)];
        let tenant = self.tenants[self.tenant(index)];
        let arrival = clock.unix();
        let not_after = arrival + u64::try_from(self.deadline.as_millis()).unwrap_or(u64::MAX);
        let request = PlaceRequest {
            operation: operation(self.seed, index),
            tenant,
            arrival: UnixMs(arrival),
            not_after: UnixMs(not_after),
            queue_until: UnixMs(u64::MAX),
            request: shape.request.clone(),
            meanings: self.meanings.clone(),
            constraints: shape.constraints.clone(),
            workload: workload_of(tenant, self.workload_bytes),
            kind: CreateKind::Create { stock: None },
        };
        // The first poll is the submission: what it takes is the lock it waits for.
        let mut place = std::pin::pin!(replica.worker.place_within(request, self.deadline));
        let began = std::time::Instant::now();
        let first =
            std::future::poll_fn(|cx| std::task::Poll::Ready(place.as_mut().poll(cx))).await;
        let door = began.elapsed();
        let outcome = match first {
            std::task::Poll::Ready(outcome) => outcome,
            std::task::Poll::Pending => place.await,
        };
        // The load's caller takes each sandbox, so none is ended as a stray.
        let outcome = outcome.map(Delivered::accept);
        self.answer(index, outcome.as_ref(), door, &clock);
    }

    fn answer(
        &self,
        index: u64,
        outcome: std::result::Result<&(), &Unplaceable>,
        door: Duration,
        clock: &CellClock,
    ) {
        let lost = self.loses_answers && mix(index).is_multiple_of(100);
        if let Some(slot) = usize::try_from(index)
            .ok()
            .and_then(|at| self.slots.get(at))
            .filter(|_| !lost)
        {
            let now = clock.load_us();
            let waited = now - slot.submitted_us().unwrap_or(now).min(now);
            let ending = match outcome {
                Ok(_) => Ending::Ready,
                Err(_) if u128::from(waited) >= self.deadline.as_micros() => Ending::TimedOut,
                Err(_) => Ending::Failed,
            };
            if let Err(unplaceable) = outcome {
                *self
                    .reasons
                    .lock()
                    .entry(name_of(&unplaceable.reason))
                    .or_default() += 1;
            }
            slot.ended.store(now, Ordering::Release);
            slot.door.store(
                u32::try_from(door.as_nanos()).unwrap_or(u32::MAX),
                Ordering::Relaxed,
            );
            slot.ending.store(
                match ending {
                    Ending::Ready => 1,
                    Ending::Failed => 2,
                    Ending::TimedOut => 3,
                },
                Ordering::Release,
            );
        }
        self.open.fetch_sub(1, Ordering::AcqRel);
        self.answered.notify_one();
    }

    /// Callers that wait now.
    pub(crate) fn waiting(&self) -> u64 {
        self.open.load(Ordering::Acquire)
    }

    /// Waits until no caller waits.
    pub(crate) async fn answered(&self) {
        while self.waiting() > 0 {
            self.answered.notified().await;
        }
    }
}

/// A reason's name in a report.
fn name_of(reason: &Reason) -> String {
    match reason {
        Reason::QueueFull => "queue_full".to_owned(),
        Reason::QuotaExceeded => "quota_exceeded".to_owned(),
        Reason::Unsupported => "unsupported".to_owned(),
        Reason::Unplaced(Unplaced::OutcomeAmbiguous) => "outcome_ambiguous".to_owned(),
        Reason::Unplaced(why) => format!("unplaced: {why:?}"),
        Reason::Failed { class, code, .. } => format!("failed: {class:?} {code:?}"),
        Reason::Rejected { code, .. } => format!("rejected: {code:?}"),
        Reason::DeadlineExceeded => "deadline_exceeded".to_owned(),
        Reason::Cancelled => "cancelled".to_owned(),
        Reason::Duplicate => "duplicate".to_owned(),
    }
}
