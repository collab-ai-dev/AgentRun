//! One flight's fetch: its plan's attempts under a scheduler place, then its cache write.
//!
//! - Each pass tries the plan's sources in order; a foreground read races the primary and one
//!   secondary. "Not now" is retried within the read's deadline; "not here" and a refused
//!   credential leave the plan for the rest of the fetch; a source whose credential is pending
//!   spends no attempt; a busy peer is passed over.
//! - Between passes a backoff of 10 ms doubling to 1 s, half of it drawn at random; a pass holds
//!   neither its scheduler place nor its grant during the backoff. A promotion restarts the
//!   backoff and cuts a sleep short.
//! - An attempt ends at the read's deadline or 5 s, whichever is first, and asks only from the
//!   chunk where the delivered bytes stop.
//! - A guest-blocking read with one origin in play asks the origin again once the request has been
//!   silent for the origin's p95 first-byte time (at most half the attempt timeout), spending a
//!   hedge; the silent request stays in flight and the flight keeps each byte once.
//! - A guest's place goes back when the bytes its read lacks have arrived; the rest streams on.
//! - A guest's run is written behind its answer when the write-behind room has space, else not at
//!   all; a background run is written before its fetch lets its place go.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::broker::{BrokerInner, SourceSlot};
use crate::contents::ObjectEntry;
use crate::flight::{Flight, FlightEnd};
use crate::metrics::Read;
use crate::object::{ObjectRef, ReadKind};
use crate::plan::{PlanMode, SourcePlan, built_in};
use crate::provider::ProviderOutcome;
use crate::scheduler::{Permit, RequestClass};
use crate::source::{FetchRequest, Priority, SourceFailure, SourceFault, SourceKind};

/// One flight to fetch.
pub(crate) struct FetchJob {
    pub broker: Arc<BrokerInner>,
    pub entry: Arc<ObjectEntry>,
    pub object: ObjectRef,
    pub flight: Arc<Flight>,
    pub kind: ReadKind,
    /// The object offset up to which the claiming read lacks bytes.
    pub lacks_end: u64,
    /// For a doubled window with a readahead percent above 0: the window asked after it once
    /// that share arrived.
    pub ahead_window: Option<u64>,
}

/// Runs a fetch to its end: the flight completes and is written, or fails.
pub(crate) async fn run(job: FetchJob) {
    match fetch(&job).await {
        Ok(permit) => settle(&job, permit).await,
        Err(reason) => {
            job.broker.stats.count(Read::SourceFailures, 1);
            // It leaves the table first: who looks past its failure finds it there no more.
            job.entry.release(&job.flight);
            job.flight.finish(FlightEnd::Failed(reason.into()));
            job.flight.end_write(false);
        }
    }
}

fn class_of(job: &FetchJob) -> (RequestClass, bool) {
    if job.flight.is_demand() {
        return (RequestClass::Demand, false);
    }
    match (job.kind, job.flight.start_waits()) {
        (ReadKind::Guest, _) => (RequestClass::Demand, false),
        (ReadKind::Startup { urgent }, joined) => {
            let urgent = urgent || joined == Some(true);
            (job.broker.settings.background_class, urgent)
        }
        // A start joined it: it waits with the starts.
        (ReadKind::Fill, Some(urgent)) => (RequestClass::Startup, urgent),
        // A fill's broker says what it fills; whatever else reads as a fill waits with the disks.
        (ReadKind::Fill, None) => match job.broker.settings.background_class {
            RequestClass::MemoryFill => (RequestClass::MemoryFill, false),
            _ => (RequestClass::DiskFill, false),
        },
    }
}

/// Waits for a place; a background wait that a guest comes to join becomes a demand place
/// outside the ceiling, and a fill's that a start comes to join a place of the startup class.
async fn acquire(job: &FetchJob) -> Permit {
    let scheduler = &job.broker.engine.scheduler;
    let key = job.broker.id;
    loop {
        let (class, urgent) = class_of(job);
        if class == RequestClass::Demand {
            // A flight claimed by a guest takes a place under the ceiling; one promoted while it
            // waited starts outside it.
            let outside = job.kind != ReadKind::Guest;
            return scheduler
                .acquire(RequestClass::Demand, key, false, outside)
                .await;
        }
        tokio::select! {
            permit = scheduler.acquire(class, key, urgent, false) => return permit,
            () = job.flight.raised(|| class_of(job) != (class, urgent)) => {
                if job.flight.is_demand() {
                    // A guest joined it while it waited for its place: a promotion too.
                    scheduler.promoted_waiting();
                }
            }
        }
    }
}

struct Attempts {
    set: JoinSet<(usize, Result<(), SourceFailure>)>,
    /// The source of each running attempt, by its task ID.
    running: Vec<usize>,
    /// Every attempt of the pass, in the order they started.
    started: Vec<Silence>,
}

/// An attempt that waits for its answer.
#[derive(Clone, Debug)]
struct Silence {
    /// Its source.
    index: usize,
    since: Instant,
    /// The source answered, and counted the time itself, or the attempt ended without an answer.
    over: Arc<AtomicBool>,
}

impl Silence {
    fn is_over(&self) -> bool {
        self.over.load(Ordering::Relaxed)
    }
}

/// Fetches until the flight is complete; answers the place still held, or why it failed.
async fn fetch(job: &FetchJob) -> Result<Option<Permit>, String> {
    let broker = &job.broker;
    let settings = &broker.settings;
    let flight = &job.flight;
    let mut permit = Some(acquire(job).await);
    let mut demand = permit
        .as_ref()
        .is_some_and(|p| p.class() == Some(RequestClass::Demand));
    let deadline = Instant::now()
        + if demand {
            settings.guest_deadline
        } else {
            settings.background_deadline
        };
    let slots = broker.sources_for(&job.object, !demand, flight.id());
    let kinds: Vec<SourceKind> = slots.iter().map(|s| s.source.kind()).collect();
    let Some(plan) = built_in(&kinds, demand, settings.background_peer_first) else {
        return Err(format!("{} has no remote source", job.object.name));
    };
    if demand && plan.mode == PlanMode::Single {
        broker.engine.hedges.earn();
    }
    let mut excluded = vec![false; slots.len()];
    let mut started: u16 = 0;
    let mut backoff = settings.first_backoff;
    let mut last_reason = String::from("no attempt answered");
    let mut hedged = false;
    let mut ahead_asked = false;
    let mut passes = 0u32;
    loop {
        passes += 1;
        if passes > 1 {
            broker.stats.count(Read::SourceRetries, 1);
        }
        let order: Vec<usize> = plan
            .order()
            .into_iter()
            .filter(|&i| !excluded[i])
            .filter(|&i| {
                let now = Instant::now();
                // The peer that a background read leads with may be busy: the read waits for it.
                slots[i].provider.as_ref().is_none_or(|p| {
                    p.available(!demand, now) || (!demand && i == plan.primary && !p.cooled(now))
                })
            })
            .collect();
        if order.is_empty() && excluded.iter().all(|e| *e) {
            return Err(format!("every source left the plan: {last_reason}"));
        }
        let mut next = 0usize;
        let mut attempts = Attempts {
            set: JoinSet::new(),
            running: Vec::new(),
            started: Vec::new(),
        };
        // The silent request that a hedge was sent beside.
        let mut hedged_against: Option<Silence> = None;
        let mut last_progress = Instant::now();
        let mut delivered = flight.delivered();
        loop {
            // A promoted background read races as a foreground one would.
            let max_active = if demand {
                plan.max_active_attempts.max(1) as usize
            } else {
                1
            };
            while attempts.set.len() < max_active && next < order.len() {
                let optional = !attempts.set.is_empty();
                let allowed = if optional {
                    plan.optional_allowed(started)
                } else {
                    plan.failover_allowed(started)
                };
                if !allowed {
                    break;
                }
                let index = order[next];
                next += 1;
                let wait = !demand && index == plan.primary;
                start_attempt(job, &mut attempts, &slots, index, deadline, demand, wait);
                started += 1;
                last_progress = Instant::now();
            }
            if attempts.set.is_empty() {
                break;
            }
            let hedge_at = hedge_at(job, &plan, &slots, &attempts, demand, hedged, last_progress);
            let was_demand = demand;
            tokio::select! {
                joined = attempts.set.join_next() => {
                    let Some(joined) = joined else { break };
                    let Ok((index, result)) = joined else { continue };
                    if let Some(at) = attempts.running.iter().position(|&i| i == index) {
                        attempts.running.remove(at);
                    }
                    match result {
                        Ok(()) => {}
                        Err(failure) => {
                            match failure.fault {
                                SourceFault::NotHere | SourceFault::Refused => excluded[index] = true,
                                SourceFault::NotReady => started = started.saturating_sub(1),
                                SourceFault::NotNow | SourceFault::Busy => {}
                            }
                            last_reason = failure.to_string();
                        }
                    }
                }
                () = flight.changed_since(delivered) => {
                    delivered = flight.delivered();
                    last_progress = Instant::now();
                }
                () = sleep_until_opt(hedge_at) => {
                    if let Some(index) = attempts.running.first().copied()
                        && plan.optional_allowed(started)
                        && broker.engine.hedges.try_spend()
                    {
                        hedged = true;
                        broker.stats.count(Read::Hedges, 1);
                        hedged_against = attempts
                            .started
                            .iter()
                            .rfind(|one| one.index == index && !one.is_over())
                            .cloned();
                        start_attempt(job, &mut attempts, &slots, index, deadline, demand, false);
                        started += 1;
                    } else {
                        hedged = true;
                    }
                }
                () = flight.promoted(), if !was_demand => {
                    demand = true;
                    if let Some(permit) = &permit {
                        permit.promote();
                    }
                }
                () = tokio::time::sleep_until(deadline) => {
                    attempts.set.abort_all();
                    return Err(format!("the deadline passed: {last_reason}"));
                }
            }
            if flight.end() == Some(FlightEnd::Complete) {
                attempts.set.abort_all();
                // A request that its hedge overtook took at least this long. Left out, the slowest
                // requests would be missing from the times that say when to hedge.
                if let Some(silent) = hedged_against.filter(|silent| !silent.is_over())
                    && let Some(times) = slots[silent.index].source.first_byte_times()
                {
                    times.record(silent.since.elapsed());
                }
                return Ok(permit);
            }
            if matches!(flight.end(), Some(FlightEnd::Withdrawn)) {
                attempts.set.abort_all();
                return Err("the run was withdrawn".to_owned());
            }
            if demand && flight.start() + flight.delivered() >= job.lacks_end {
                // The bytes the claiming read lacks arrived: its place goes back.
                permit = None;
            }
            if !ahead_asked
                && let Some(window) = readahead_after(job)
                && flight.delivered() * 100
                    >= flight.len() * u64::from(broker.settings.readahead_percent)
            {
                ahead_asked = true;
                broker.ask_ahead(&job.object, &job.entry, flight.run().end, window);
            }
        }
        // The pass ended without the run.
        if Instant::now() >= deadline {
            return Err(format!("the deadline passed: {last_reason}"));
        }
        if !plan.failover_allowed(started) {
            return Err(format!("{started} attempts failed: {last_reason}"));
        }
        if excluded.iter().all(|e| *e) {
            return Err(format!("every source left the plan: {last_reason}"));
        }
        // A pass holds neither its place nor its grant during the backoff.
        drop(permit.take());
        let wait = jittered(backoff, flight.id() ^ u64::from(passes));
        let was_demand = flight.is_demand();
        tokio::select! {
            () = tokio::time::sleep(wait) => {
                backoff = (backoff * 2).min(settings.max_backoff);
            }
            () = flight.promoted(), if !was_demand => {
                demand = true;
                backoff = settings.first_backoff;
            }
        }
        if Instant::now() >= deadline {
            return Err(format!("the deadline passed: {last_reason}"));
        }
        permit = Some(acquire(job).await);
        demand = demand || flight.is_demand();
    }
}

/// The window after a doubled window, asked once a share of it arrived (a percent above 0).
fn readahead_after(job: &FetchJob) -> Option<u64> {
    job.ahead_window
}

async fn sleep_until_opt(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// When a silent attempt hedges, if it may.
fn hedge_at(
    job: &FetchJob,
    plan: &SourcePlan,
    slots: &[SourceSlot],
    attempts: &Attempts,
    demand: bool,
    hedged: bool,
    last_progress: Instant,
) -> Option<Instant> {
    let settings = &job.broker.settings;
    if !settings.hedge || !demand || hedged || attempts.running.len() != 1 {
        return None;
    }
    let index = *attempts.running.first()?;
    // Only an origin hedges: a read racing a peer hedges only when its peer is not in play.
    if matches!(slots[index].source.kind(), SourceKind::Peer(_)) {
        return None;
    }
    let _ = plan;
    let times = slots[index].source.first_byte_times()?;
    if times.recorded() < settings.hedge_min_requests {
        return None;
    }
    let quantile = times.quantile(job.broker.engine.settings.hedge_quantile)?;
    let silence = quantile.min(settings.attempt_timeout / 2);
    Some(last_progress + silence)
}

/// Half the wait, plus up to half again drawn from `seed`.
fn jittered(wait: Duration, seed: u64) -> Duration {
    let mut rng = crate::provider::SplitMix64::new(seed);
    let fraction = (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
    wait / 2 + (wait / 2).mul_f64(fraction)
}

fn start_attempt(
    job: &FetchJob,
    attempts: &mut Attempts,
    slots: &[SourceSlot],
    index: usize,
    deadline: Instant,
    demand: bool,
    wait: bool,
) {
    job.broker.stats.count(Read::SourceAttempts, 1);
    let slot = slots[index].clone();
    let flight = Arc::clone(&job.flight);
    let object = job.object;
    let attempt_end = deadline.min(Instant::now() + job.broker.settings.attempt_timeout);
    let stats = Arc::clone(&job.broker);
    attempts.running.push(index);
    let over = Arc::new(AtomicBool::new(false));
    attempts.started.push(Silence {
        index,
        since: Instant::now(),
        over: Arc::clone(&over),
    });
    attempts.set.spawn(async move {
        let result = attempt(
            &slot,
            &flight,
            object,
            attempt_end,
            demand,
            wait,
            &stats,
            &over,
        )
        .await;
        over.store(true, Ordering::Relaxed);
        (index, result)
    });
}

/// One request to one source, its bytes delivered into the flight as they arrive. With `wait` a
/// provider with no place left is waited for, and not answered busy at once. `answered` is set
/// once the source answered.
#[allow(clippy::too_many_arguments)]
async fn attempt(
    slot: &SourceSlot,
    flight: &Arc<Flight>,
    object: ObjectRef,
    attempt_end: Instant,
    demand: bool,
    wait: bool,
    broker: &BrokerInner,
    answered: &AtomicBool,
) -> Result<(), SourceFailure> {
    let end = flight.start() + flight.len();
    let in_flight = match &slot.provider {
        Some(provider) => {
            let (now, bytes) = (Instant::now(), end.saturating_sub(flight.resume_offset()));
            let place = if wait {
                provider.start_waiting(bytes, attempt_end).await
            } else {
                provider.start(bytes, now)
            };
            match place {
                Some(read) => Some(read),
                // Past what the provider granted: busy, answered by this node itself.
                None => return Err(SourceFailure::new(SourceFault::Busy, "no read permit left")),
            }
        }
        None => None,
    };
    // Another source may have brought bytes while this one was waited for.
    let from = flight.resume_offset();
    if from >= end {
        return Ok(());
    }
    let request = FetchRequest {
        object,
        offset: from,
        length: end - from,
        deadline: attempt_end,
        priority: if demand {
            Priority::Foreground
        } else {
            Priority::Background
        },
    };
    if slot.seeded {
        crate::metrics::METRICS.seeded_read();
    }
    let outcome = tokio::time::timeout_at(attempt_end, async {
        let mut body = slot.source.fetch(request).await?;
        answered.store(true, Ordering::Relaxed);
        let mut offset = from;
        while let Some(frame) = body.next().await? {
            let len = frame.len() as u64;
            flight.deliver_counted(offset, frame, |kept| {
                broker.stats.count(Read::FetchedBytes, kept);
                if slot.provider.is_some() {
                    crate::metrics::METRICS.peer_fetched(kept);
                }
            });
            offset += len;
            if flight.end().is_some() {
                break;
            }
        }
        if offset < end && flight.end().is_none() {
            return Err(SourceFailure::new(
                SourceFault::NotNow,
                "an early end of body",
            ));
        }
        Ok(())
    })
    .await
    .unwrap_or_else(|_| {
        Err(SourceFailure::new(
            SourceFault::NotNow,
            "the attempt timed out",
        ))
    });
    if let (Some(provider), Some(read)) = (&slot.provider, in_flight) {
        let now = Instant::now();
        let result = match &outcome {
            Ok(()) => ProviderOutcome::Served { granted: 8 },
            Err(failure) if failure.fault == SourceFault::Busy => ProviderOutcome::Busy {
                background: !demand,
                granted: 8,
            },
            Err(_) => ProviderOutcome::Failed,
        };
        provider.finish(read, result, now);
    }
    outcome
}

/// Writes a complete run to the cache, then takes its flight out of the table. The flight
/// leaves the table before its write is marked over: work that waited for the write and looks
/// again finds the run in the cache, or claims what is missing anew rather than this run again.
async fn settle(job: &FetchJob, permit: Option<Permit>) {
    let broker = &job.broker;
    let flight = &job.flight;
    if flight.ahead().is_some() && flight.guests() == 0 {
        broker.arm_trigger(&job.entry, flight);
    }
    let Some(cache) = broker.cache.clone() else {
        drop(permit);
        job.entry.release(flight);
        flight.end_write(false);
        return;
    };
    let held = if flight.is_demand() {
        // A guest's place goes back with its bytes; the run is written behind, or not at all.
        drop(permit);
        match broker.engine.guest_room.try_take(flight.len()) {
            Some(room) => (Some(room), None),
            None => {
                broker.stats.count(Read::CacheWritesSkipped, 1);
                job.entry.release(flight);
                flight.end_write(false);
                return;
            }
        }
    } else {
        // A background run keeps its place until written.
        (
            Some(broker.engine.background_room.take(flight.len()).await),
            permit,
        )
    };
    let stored = if flight.begin_write() {
        let object = job.object;
        let first = flight.run().start;
        let run = flight.segments();
        // A blocking thread under a cache-write permit of the run's class: a guest's read never
        // queues behind a write, and a write past its permits waits as a task.
        let lane = if flight.is_demand() {
            &broker.engine.guest_writes
        } else {
            &broker.engine.background_writes
        };
        let written = lane
            .run(&broker.runtime, move || {
                cache.write_run(&object, first, &run)
            })
            .await;
        let stored = matches!(written, Some(Ok(())));
        if !stored {
            broker.stats.count(Read::CacheWriteFailures, 1);
        }
        Some(stored)
    } else {
        None
    };
    drop(held);
    job.entry.release(flight);
    if let Some(stored) = stored {
        flight.end_write(stored);
    }
}
