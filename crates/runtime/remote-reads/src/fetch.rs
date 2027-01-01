//! One flight's fetch: its plan's attempts under a scheduler place, then its cache write.
//!
//! - Each pass tries the plan's sources in order; a foreground read races the primary and one
//!   secondary. "Not now" is retried: by a guest's read until its deadline, by background work for
//!   the plan's number of attempts. "Not here" and a refused credential leave the plan for the rest
//!   of the fetch; a source whose credential is pending and a busy peer spend no attempt.
//! - While the origin is down (see [`agentrun_origin::Outage`]) a read asks the other sources, and
//!   where it has none it waits for its turn at the origin with no scheduler place.
//! - Between passes a backoff of 10 ms doubling to 1 s, half of it drawn at random; a pass holds
//!   neither its scheduler place nor its grant during the backoff. A promotion restarts the
//!   backoff and cuts a sleep short.
//! - An attempt ends at the read's deadline or 5 s, whichever is first, and asks only from the
//!   chunk where the delivered bytes stop.
//! - A race takes one of the process's places for races. With none free the quicker source goes
//!   first, and the second once the first was silent for as long as a hedge waits.
//! - A guest-blocking read with one origin in play asks the origin again once the request has been
//!   silent for the origin's p95 first-byte time (at most half the attempt timeout), spending a
//!   hedge; the silent request stays in flight and the flight keeps each byte once.
//! - Once the run is whole, a losing request whose answer has at most 256 KiB left is read to its
//!   end, for 50 ms at most and at most 32 at once, so that its connection is used again; any
//!   other is cancelled.
//! - A guest's place goes back when the bytes its read lacks have arrived; the rest streams on.
//! - A fetch ends early once nobody waits for it: the reads that waited left without a byte, or
//!   its broker has no holder any more. One of which half is here goes on, into the cache.
//! - A window asked ahead takes its share of the window budget with its place, and not while it
//!   waits for one; with no room it is cut to the first window, which takes none.
//! - A guest's run is written behind its answer when the write-behind room has space, else not at
//!   all; a background run lets its place go once the background room took it, and with no room
//!   once it is written. Which of the two a run is says who asked for it first: a guest that joined
//!   a background run takes none of the guests' room for it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_origin::Outage;
use tokio::sync::OwnedSemaphorePermit;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::Instant;

use crate::broker::{BrokerInner, BrokerSettings, SourceSlot};
use crate::contents::ObjectEntry;
use crate::flight::{Flight, FlightEnd};
use crate::metrics::{AskedSource, METRICS, Read};
use crate::object::{ObjectRef, ReadKind};
use crate::plan::{SourcePlan, built_in};
use crate::provider::{ProviderOutcome, ProviderRecord};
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
    let mut lost = Lost {
        job: &job,
        is_over: false,
    };
    let fetched = tokio::select! {
        biased;
        fetched = fetch(&job) => fetched,
        () = nobody_waits(&job) => {
            job.broker.stats.count(Read::FetchesLeft, 1);
            Err(FlightEnd::Lost)
        }
    };
    match fetched {
        Ok(permit) => settle(&job, permit).await,
        Err(end) => {
            if end != FlightEnd::Lost {
                job.broker.stats.count(Read::SourceFailures, 1);
            }
            end_without_bytes(&job, end);
        }
    }
    lost.is_over = true;
}

/// Waits until the run is for nobody ([`Flight::is_for_nobody`]).
async fn nobody_waits(job: &FetchJob) {
    let retired = &job.broker.retired;
    loop {
        let (left, ended) = (job.flight.left().notified(), retired.told());
        tokio::pin!(left, ended);
        left.as_mut().enable();
        ended.as_mut().enable();
        if job.flight.is_for_nobody(retired.is_retired()) {
            return;
        }
        tokio::select! {
            () = left => {}
            () = ended => {}
        }
    }
}

fn end_without_bytes(job: &FetchJob, end: FlightEnd) {
    // It leaves the table first: who looks past its failure finds it there no more.
    job.entry.release(&job.flight);
    job.flight.finish(end);
    job.flight.end_write(false);
}

/// Ends the flight of a fetch whose task died: a panic in it, or the end of its runtime. Else the
/// flight stayed in the table as one that runs, and every read of its chunks waited on it until
/// its deadline, for as long as the process lives.
struct Lost<'a> {
    job: &'a FetchJob,
    is_over: bool,
}

impl Drop for Lost<'_> {
    fn drop(&mut self) {
        if !self.is_over {
            tracing::error!(object = %self.job.object.name, chunks = ?self.job.flight.run(), "a fetch ended without an answer");
            self.job.broker.stats.count(Read::SourceFailures, 1);
            end_without_bytes(self.job, FlightEnd::Lost);
        }
    }
}

fn class_of(job: &FetchJob) -> (RequestClass, bool) {
    if job.flight.is_demand() {
        return (RequestClass::Demand, false);
    }
    let (class, urgent) = kind_class(job.kind, job.broker.settings.background_class);
    match (job.kind, job.flight.start_waits()) {
        (ReadKind::Startup { .. }, joined) => (class, urgent || joined == Some(true)),
        // A start joined it: it waits with the starts.
        (ReadKind::Fill, Some(urgent)) => (RequestClass::Startup, urgent),
        _ => (class, urgent),
    }
}

/// The scheduler class of a read of `kind` that nobody joined, by a broker of `background_class`,
/// and whether it waits in the urgent lane.
pub(crate) fn kind_class(kind: ReadKind, background_class: RequestClass) -> (RequestClass, bool) {
    match kind {
        ReadKind::Guest => (RequestClass::Demand, false),
        ReadKind::Startup { urgent } => (background_class, urgent),
        // A fill's broker says what it fills; whatever else reads as a fill waits with the disks.
        ReadKind::Fill => match background_class {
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

/// [`acquire`], for a flight a guest waits on no later than `deadline`; one that a guest comes to
/// join while it waits has its deadline from its place on.
async fn place_by(job: &FetchJob, deadline: Instant) -> Option<Permit> {
    if job.flight.is_demand() {
        tokio::time::timeout_at(deadline, acquire(job)).await.ok()
    } else {
        Some(acquire(job).await)
    }
}

/// The most a losing request may have left to be read to its end: less than a new connection
/// and its handshake cost.
const LOSER_REST: u64 = 256 << 10;
/// How long a losing request is read on.
const LOSER_TIME: Duration = Duration::from_millis(50);
/// The fetches that read a losing request to its end, at once.
pub(crate) const LOSERS: usize = 32;

struct Attempts {
    /// Each attempt's source, whether a time limit ended it, and how it ended.
    set: JoinSet<(usize, bool, Result<(), SourceFailure>)>,
    /// The source of each running attempt, by its task ID.
    running: Vec<usize>,
    /// Every attempt of the pass, in the order they started.
    started: Vec<Attempt>,
}

/// One attempt of a pass.
#[derive(Clone, Debug)]
struct Attempt {
    /// Its source.
    index: usize,
    since: Instant,
    told: Arc<Told>,
    task: AbortHandle,
}

/// What an attempt tells its fetch while it runs.
#[derive(Debug)]
struct Told {
    /// The source answered, and counted the time itself, or the attempt ended without an answer.
    answered: AtomicBool,
    /// The bytes it still waits for.
    left: AtomicU64,
    /// The bytes it brought that the flight kept.
    kept: AtomicU64,
    /// Its time ended it.
    cut: AtomicBool,
}

impl Attempt {
    fn is_silent(&self) -> bool {
        !self.told.answered.load(Ordering::Relaxed)
    }

    /// Whether it runs on though its run is whole. The attempt that brought the last bytes has
    /// none left, whether or not its task is over yet.
    fn lost(&self) -> bool {
        self.told.left.load(Ordering::Relaxed) > 0 && !self.task.is_finished()
    }
}

/// A request that a hedge was sent beside, and the hedge.
struct Overtaken {
    silent: Option<Attempt>,
    hedge: Attempt,
}

/// Lets a whole run's losing attempts go: one with little left is read to its end, so that its
/// connection is kept, and the others are cancelled. The time of a request that its hedge
/// overtook counts from here: it took at least as long as it waited. Left out, the slowest
/// requests would be missing from the times that say when to hedge.
fn let_losers_go(
    job: &FetchJob,
    attempts: Attempts,
    slots: &[SourceSlot],
    overtaken: Option<Overtaken>,
) {
    let broker = &job.broker;
    let mut set = attempts.set;
    let (mut few_left, mut cut) = (Vec::new(), Vec::new());
    for one in attempts.started.into_iter().filter(Attempt::lost) {
        if one.told.left.load(Ordering::Relaxed) <= LOSER_REST {
            few_left.push(one);
        } else {
            cut.push(one);
        }
    }
    let place = if few_left.is_empty() {
        None
    } else {
        Arc::clone(&broker.engine.losers).try_acquire_owned().ok()
    };
    if place.is_none() {
        cut.append(&mut few_left);
    }
    // Asked for as each goes: one that began to answer meanwhile was not outrun.
    let provider_of = |one: &Attempt| slots[one.index].provider.clone();
    for one in &cut {
        outrun(one, provider_of(one));
        one.task.abort();
    }
    let few_left: Vec<_> = (few_left.into_iter())
        .map(|one| (provider_of(&one), one))
        .collect();
    broker.stats.count(Read::LosersCut, cut.len() as u64);
    if let Some(overtaken) = &overtaken
        && overtaken.hedge.told.kept.load(Ordering::Relaxed) > 0
    {
        broker.stats.count(Read::HedgesWon, 1);
    }
    let silent = overtaken.and_then(|overtaken| overtaken.silent);
    let source = silent
        .as_ref()
        .map(|silent| Arc::clone(&slots[silent.index].source));
    let count_silence = move || {
        if let (Some(silent), Some(source)) = (silent, source)
            && silent.is_silent()
            && let Some(times) = source.first_byte_times()
        {
            times.record(silent.since.elapsed());
        }
    };
    let Some(place) = place else {
        count_silence();
        return;
    };
    let broker = Arc::clone(broker);
    let runtime = broker.runtime.clone();
    runtime.spawn(async move {
        let all = async { while set.join_next().await.is_some() {} };
        let _ = tokio::time::timeout(LOSER_TIME, all).await;
        for (provider, one) in few_left {
            let read = if one.told.left.load(Ordering::Relaxed) == 0 {
                Read::LosersDrained
            } else {
                outrun(&one, provider);
                Read::LosersCut
            };
            broker.stats.count(read, 1);
        }
        count_silence();
        // What is still running goes with its set.
        drop(set);
        drop(place);
    });
}

/// Tells the provider that `one` asked, where it did not begin to answer.
fn outrun(one: &Attempt, provider: Option<Arc<ProviderRecord>>) {
    if let Some(provider) = provider
        && one.is_silent()
    {
        provider.outran(Instant::now());
    }
}

/// What the attempts at each source of a fetch came to: a failure names every source with its last
/// answer, not only the last failure of any.
struct Notes(Vec<Note>);

#[derive(Clone, Debug, Default)]
struct Note {
    tries: u32,
    /// Its last answer, or the last failure to get one.
    said: Option<String>,
    /// The last attempt ended at a time limit, with no answer.
    cut: bool,
}

impl Notes {
    fn cut(&mut self, index: usize) {
        self.0[index].cut = true;
    }

    fn said(&mut self, index: usize, failure: &SourceFailure) {
        let note = &mut self.0[index];
        note.cut = false;
        note.said = Some(failure.to_string());
    }

    fn text(&self, slots: &[SourceSlot]) -> String {
        let asked = (self.0.iter().zip(slots))
            .filter(|(note, _)| note.tries > 0)
            .map(|(note, slot)| {
                let name = match slot.source.kind() {
                    SourceKind::ObjectStorage => "the origin".to_owned(),
                    SourceKind::Registry => "the registry".to_owned(),
                    SourceKind::Peer(provider) => format!("peer {}", provider.instance),
                };
                let said = match (&note.said, note.cut) {
                    (Some(said), false) => said.clone(),
                    (Some(said), true) => format!("{said}, and then no answer in time"),
                    (None, _) => "no answer in time".to_owned(),
                };
                format!("{name}: {said} ({} tries)", note.tries)
            })
            .collect::<Vec<_>>();
        if asked.is_empty() {
            "no source was asked".to_owned()
        } else {
            asked.join("; ")
        }
    }
}

/// Fetches until the flight is complete; answers the place still held, or how the flight ends.
async fn fetch(job: &FetchJob) -> Result<Option<Permit>, FlightEnd> {
    let broker = &job.broker;
    let settings = &broker.settings;
    let flight = &job.flight;
    // A guest waits for its place too, and its time runs: a fetch whose reader has gone is not
    // begun. Background work has its whole time once it has its place, and so has a flight that a
    // guest joined while it waited for one.
    let readers_end = Instant::now() + settings.guest_deadline;
    let Some(first) = place_by(job, readers_end).await else {
        return Err(FlightEnd::Failed(
            "the deadline passed while the read waited for its place".into(),
        ));
    };
    if !broker.pay_ahead(job) {
        // A shorter window took its place in the table and waits for its own place.
        return Err(FlightEnd::Lost);
    }
    let mut permit = Some(first);
    flight.grant();
    let mut demand = permit
        .as_ref()
        .is_some_and(|p| p.class() == Some(RequestClass::Demand));
    let deadline = if job.kind.is_guest() {
        readers_end
    } else if demand {
        Instant::now() + settings.guest_deadline
    } else {
        Instant::now() + settings.background_deadline
    };
    let mut slots = broker.sources_for(&job.object, !demand, flight.id());
    let Some(mut plan) = plan_of(&slots, demand, settings) else {
        let reason = format!("{} has no remote source", job.object.name);
        return Err(FlightEnd::Refused(reason.into()));
    };
    // The plan is a guest's: one that joins later may ask sources that background reads leave alone.
    let mut is_guests_plan = demand;
    let mut excluded = vec![false; slots.len()];
    let mut started: u16 = 0;
    let mut backoff = settings.first_backoff;
    let mut notes = Notes(vec![Note::default(); slots.len()]);
    let refused = |notes: &Notes, slots: &[SourceSlot]| {
        let reason = format!("every source left the plan: {}", notes.text(slots));
        FlightEnd::Refused(reason.into())
    };
    let past_deadline = |notes: &Notes, slots: &[SourceSlot]| {
        FlightEnd::Failed(format!("the deadline passed: {}", notes.text(slots)).into())
    };
    let mut ahead_asked = false;
    let mut passes = 0u32;
    loop {
        passes += 1;
        // Each pass may hedge once: a pass that failed says nothing of the next one's silence.
        let mut hedged = false;
        if passes > 1 {
            broker.stats.count(Read::SourceRetries, 1);
        }
        if demand && !is_guests_plan {
            is_guests_plan = true;
            add_sources(job, &mut slots, &mut excluded, &mut notes);
            plan = plan_of(&slots, true, settings).unwrap_or(plan);
        }
        if excluded.iter().all(|e| *e) {
            return Err(refused(&notes, &slots));
        }
        // An origin that is down holds back no read that another source may serve. Where it is the
        // only one left, the read waits for its turn to ask, and holds no place meanwhile.
        let is_alone = (0..slots.len()).all(|i| excluded[i] || outage(&slots[i]).is_some());
        let mut order = pass_order(&plan, &slots, &excluded, demand, true);
        let waits_for = (order.iter())
            .find_map(|&i| outage(&slots[i]))
            .filter(|_| is_alone);
        if let Some(outage) = waits_for {
            drop(permit.take());
            let turn = tokio::time::timeout_at(deadline, outage.turn()).await;
            let place = match turn {
                Ok(()) => place_by(job, deadline).await,
                Err(_) => None,
            };
            if place.is_none() {
                return Err(past_deadline(&notes, &slots));
            }
            permit = place;
            demand = demand || flight.is_demand();
        }
        order.retain(|&i| is_alone || outage(&slots[i]).is_none());
        let races = &broker.engine.races;
        if demand && races.available_permits() == 0 {
            quicker_first(&mut order, &slots);
        }
        let mut race: Option<OwnedSemaphorePermit> = None;
        // With no place for a race: when the second source is asked beside a silent first.
        let mut second_at: Option<Instant> = None;
        let mut is_second_due = false;
        let mut has_earned = false;
        let mut next = 0usize;
        let mut attempts = Attempts {
            set: JoinSet::new(),
            running: Vec::new(),
            started: Vec::new(),
        };
        let mut overtaken: Option<Overtaken> = None;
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
                    demand || plan.failover_allowed(started)
                };
                if !allowed {
                    break;
                }
                if optional && race.is_none() && !is_second_due {
                    if second_at.is_some() {
                        break;
                    }
                    // One that never answers first is asked where the other source is silent.
                    if !is_outrun(&slots[order[next]], Instant::now()) {
                        race = Arc::clone(races).try_acquire_owned().ok();
                    }
                    if race.is_none() {
                        broker.stats.count(Read::RacesHeldBack, 1);
                        second_at = Some(Instant::now() + silence_of(job, &slots));
                        break;
                    }
                }
                let index = order[next];
                next += 1;
                let wait = !demand && index == plan.primary;
                start_attempt(job, &mut attempts, &slots, index, deadline, demand, wait);
                notes.0[index].tries += 1;
                started = started.saturating_add(1);
                last_progress = Instant::now();
            }
            if attempts.set.is_empty() {
                break;
            }
            if demand && !has_earned && attempts.running.iter().any(|&i| is_origin(&slots[i])) {
                // Every pass of a read that a guest waits for earns its share of a hedge.
                has_earned = true;
                broker.engine.hedges.earn();
            }
            let hedge_at = match second_at {
                // The second source is what follows a silence.
                Some(_) => None,
                None => hedge_at(job, &slots, &attempts, demand, hedged, last_progress),
            };
            let was_demand = demand;
            tokio::select! {
                joined = attempts.set.join_next() => {
                    let Some(joined) = joined else { break };
                    let (index, was_cut, result) = match joined {
                        Ok(ended) => ended,
                        Err(died) => {
                            let of = attempts.started.iter().find(|one| one.task.id() == died.id());
                            let Some(one) = of else { continue };
                            let fault = SourceFault::NotNow;
                            let failure = SourceFailure::new(fault, "its request's task ended");
                            (one.index, false, Err(failure))
                        }
                    };
                    if let Some(at) = attempts.running.iter().position(|&i| i == index) {
                        attempts.running.remove(at);
                    }
                    match result {
                        Ok(()) => {}
                        Err(failure) => {
                            match failure.fault {
                                SourceFault::NotHere
                                | SourceFault::Lacks
                                | SourceFault::Refused => excluded[index] = true,
                                // Neither says anything of the object or of its next attempt.
                                SourceFault::NotReady | SourceFault::Busy => {
                                    started = started.saturating_sub(1);
                                }
                                SourceFault::NotNow => {}
                            }
                            if was_cut {
                                notes.cut(index);
                            } else {
                                notes.said(index, &failure);
                            }
                        }
                    }
                    if attempts.set.len() < 2 {
                        race = None;
                    }
                }
                () = flight.changed_since(delivered) => {
                    delivered = flight.delivered();
                    last_progress = Instant::now();
                    second_at = second_at.map(|_| last_progress + silence_of(job, &slots));
                }
                () = sleep_until_opt(second_at) => {
                    second_at = None;
                    is_second_due = true;
                }
                () = sleep_until_opt(hedge_at) => {
                    if let Some(index) = attempts.running.first().copied()
                        && plan.optional_allowed(started)
                        && broker.engine.hedges.try_spend()
                    {
                        hedged = true;
                        broker.stats.count(Read::Hedges, 1);
                        let silent = attempts
                            .started
                            .iter()
                            .rfind(|one| one.index == index && one.is_silent())
                            .cloned();
                        let hedge =
                            start_attempt(job, &mut attempts, &slots, index, deadline, demand, false);
                        overtaken = Some(Overtaken { silent, hedge });
                        notes.0[index].tries += 1;
                        started = started.saturating_add(1);
                    } else {
                        hedged = true;
                    }
                }
                () = flight.promoted(), if !was_demand => {
                    demand = true;
                    if let Some(permit) = &permit {
                        permit.promote();
                    }
                    is_guests_plan = true;
                    add_sources(job, &mut slots, &mut excluded, &mut notes);
                    plan = plan_of(&slots, true, settings).unwrap_or(plan);
                    // What the pass asked stays asked; what it left alone for a background read
                    // comes now.
                    order.truncate(next);
                    let rest = pass_order(&plan, &slots, &excluded, true, is_alone);
                    order.extend(rest.iter().filter(|i| !order[..next].contains(i)).copied().collect::<Vec<_>>());
                }
                () = tokio::time::sleep_until(deadline) => {
                    for &index in &attempts.running {
                        notes.cut(index);
                    }
                    attempts.set.abort_all();
                    return Err(past_deadline(&notes, &slots));
                }
            }
            if flight.end() == Some(FlightEnd::Complete) {
                let_losers_go(job, attempts, &slots, overtaken);
                return Ok(permit);
            }
            if matches!(flight.end(), Some(FlightEnd::Withdrawn)) {
                attempts.set.abort_all();
                return Err(FlightEnd::Failed("the run was withdrawn".into()));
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
            return Err(past_deadline(&notes, &slots));
        }
        if excluded.iter().all(|e| *e) {
            return Err(refused(&notes, &slots));
        }
        // A guest has nobody who asks again for it: its read goes on until its deadline. Background
        // work is asked for again by whoever wants it.
        demand = demand || flight.is_demand();
        if !demand && !plan.failover_allowed(started) {
            let reason = format!("{started} attempts failed: {}", notes.text(&slots));
            return Err(FlightEnd::Failed(reason.into()));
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
        permit = place_by(job, deadline).await;
        if permit.is_none() {
            return Err(past_deadline(&notes, &slots));
        }
        demand = demand || flight.is_demand();
    }
}

fn is_origin(slot: &SourceSlot) -> bool {
    !matches!(slot.source.kind(), SourceKind::Peer(_))
}

/// The state of `slot`'s source where it is an origin that is down.
fn outage(slot: &SourceSlot) -> Option<&Outage> {
    slot.source.outage().filter(|outage| outage.is_down())
}

fn plan_of(slots: &[SourceSlot], demand: bool, settings: &BrokerSettings) -> Option<SourcePlan> {
    let kinds: Vec<SourceKind> = slots.iter().map(|slot| slot.source.kind()).collect();
    built_in(&kinds, demand, settings.background_peer_first)
}

/// The sources a pass may ask, in the plan's order; without an origin that is down unless
/// `with_down`.
fn pass_order(
    plan: &SourcePlan,
    slots: &[SourceSlot],
    excluded: &[bool],
    demand: bool,
    with_down: bool,
) -> Vec<usize> {
    let now = Instant::now();
    let may_ask = |i: usize| {
        // The peer that a background read leads with may be busy: the read waits for it.
        slots[i].provider.as_ref().is_none_or(|p| {
            p.available(!demand, now) || (!demand && i == plan.primary && !p.cooled(now))
        })
    };
    let mut order: Vec<usize> = (plan.order().into_iter())
        .filter(|&i| !excluded[i] && may_ask(i))
        .filter(|&i| with_down || outage(&slots[i]).is_none())
        .collect();
    if demand {
        order.sort_by_key(|&i| is_outrun(&slots[i], now));
    }
    order
}

/// Whether `slot`'s source is a peer that other sources have outrun of late.
fn is_outrun(slot: &SourceSlot, now: Instant) -> bool {
    (slot.provider.as_ref()).is_some_and(|provider| provider.is_outrun(now))
}

/// A guest came to wait on a background read: adds the providers it left alone and a guest may ask.
fn add_sources(
    job: &FetchJob,
    slots: &mut Vec<SourceSlot>,
    excluded: &mut Vec<bool>,
    notes: &mut Notes,
) {
    for slot in job.broker.sources_for(&job.object, false, job.flight.id()) {
        // The configured sources are in every list.
        let Some(provider) = &slot.provider else {
            continue;
        };
        let known = (slots.iter().filter_map(|slot| slot.provider.as_ref()))
            .any(|there| Arc::ptr_eq(there, provider));
        if !known {
            slots.push(slot);
            excluded.push(false);
            notes.0.push(Note::default());
        }
    }
}

/// Puts the first peer that answers sooner than the origin before it: where only one source is
/// asked, the quicker one is.
fn quicker_first(order: &mut [usize], slots: &[SourceSlot]) {
    let origin = (order.first())
        .and_then(|&first| slots[first].source.first_byte_times())
        .and_then(|times| times.quantile(0.5));
    let Some(origin) = origin else {
        return;
    };
    let now = Instant::now();
    let quicker = order.iter().position(|&i| {
        if is_outrun(&slots[i], now) {
            return false;
        }
        let latency = slots[i].provider.as_ref().and_then(|p| p.latency_us());
        latency.is_some_and(|us| Duration::from_micros(us) < origin)
    });
    if let Some(at) = quicker {
        order[..=at].rotate_right(1);
    }
}

/// How long the first source of a race that has no place may be silent before the second is asked,
/// where no origin's times say it.
const SECOND_AFTER: Duration = Duration::from_millis(100);

/// How long a source may be silent before another request goes out beside it.
fn silence_of(job: &FetchJob, slots: &[SourceSlot]) -> Duration {
    let settings = &job.broker.settings;
    (slots
        .iter()
        .filter_map(|slot| slot.source.first_byte_times()))
    .find(|times| times.recorded() >= settings.hedge_min_requests)
    .and_then(|times| times.quantile(job.broker.engine.settings.hedge_quantile))
    .map_or(SECOND_AFTER, |quantile| {
        quantile.min(settings.attempt_timeout / 2)
    })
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
) -> Attempt {
    let slot = slots[index].clone();
    let flight = Arc::clone(&job.flight);
    let object = job.object;
    let attempt_end = deadline.min(Instant::now() + job.broker.settings.attempt_timeout);
    let stats = Arc::clone(&job.broker);
    attempts.running.push(index);
    let told = Arc::new(Told {
        answered: AtomicBool::new(false),
        left: AtomicU64::new(flight.start() + flight.len() - flight.resume_offset()),
        kept: AtomicU64::new(0),
        cut: AtomicBool::new(false),
    });
    let telling = Arc::clone(&told);
    let since = Instant::now();
    let task = attempts.set.spawn(async move {
        let result = attempt(
            &slot,
            &flight,
            object,
            attempt_end,
            demand,
            wait,
            &stats,
            &telling,
        )
        .await;
        telling.answered.store(true, Ordering::Relaxed);
        (index, telling.cut.load(Ordering::Relaxed), result)
    });
    let started = Attempt {
        index,
        since,
        told,
        task,
    };
    attempts.started.push(started.clone());
    started
}

/// One request to one source, its bytes delivered into the flight as they arrive. With `wait` a
/// provider with no place left is waited for, and not answered busy at once. An answer whose run
/// another source completed is read on: its fetch cancels it where that does not pay.
#[allow(clippy::too_many_arguments)]
async fn attempt(
    slot: &SourceSlot,
    flight: &Arc<Flight>,
    object: ObjectRef,
    attempt_end: Instant,
    demand: bool,
    wait: bool,
    broker: &BrokerInner,
    told: &Told,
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
                // Past what the provider granted: this node sent it nothing, and spends no
                // attempt on it.
                None => {
                    METRICS.peer_read_failed(true);
                    let reason = "no read of the peer left";
                    return Err(SourceFailure::new(SourceFault::NotReady, reason));
                }
            }
        }
        None => None,
    };
    // Another source may have brought bytes while this one was waited for.
    let from = flight.resume_offset();
    if from >= end {
        told.left.store(0, Ordering::Relaxed);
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
    broker.stats.count(Read::SourceAttempts, 1);
    if slot.seeded {
        METRICS.seeded_read();
    }
    let mut granted = None;
    let id = slot.id();
    let asked = Instant::now();
    let outcome = tokio::time::timeout_at(attempt_end, async {
        let mut body = slot.source.fetch(request).await?;
        told.answered.store(true, Ordering::Relaxed);
        let source = match slot.provider {
            Some(_) => AskedSource::Peer,
            None => AskedSource::Origin,
        };
        let first_byte = METRICS.source_first_byte_seconds.with(source);
        first_byte.observe_duration(asked.elapsed());
        granted = body.granted();
        let mut offset = from;
        while offset < end {
            let Some(frame) = body.next().await? else {
                break;
            };
            let len = frame.len() as u64;
            // Told first: an attempt whose bytes made the run whole has none left.
            told.left
                .store(end.saturating_sub(offset + len), Ordering::Relaxed);
            let kept = flight.deliver_counted(offset, frame, &id, |kept| {
                told.kept.fetch_add(kept, Ordering::Relaxed);
                broker.stats.count(Read::FetchedBytes, kept);
                if slot.provider.is_some() {
                    METRICS.peer_fetched(kept);
                }
            });
            if kept < len {
                broker.stats.count(Read::DiscardedBytes, len - kept);
            }
            offset += len;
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
        told.cut.store(true, Ordering::Relaxed);
        Err(SourceFailure::new(
            SourceFault::NotNow,
            "the attempt timed out",
        ))
    });
    if let (Some(provider), Some(read)) = (&slot.provider, in_flight) {
        let ended = answered(&outcome, granted, object.name, demand);
        provider.finish(read, ended, Instant::now());
    }
    outcome
}

/// What a request of `object` to a peer, which ended as `outcome`, says of the peer; counts one that
/// failed.
pub(crate) fn answered<T>(
    outcome: &Result<T, SourceFailure>,
    granted: Option<u32>,
    object: ObjectName,
    demand: bool,
) -> ProviderOutcome {
    let metrics = &METRICS;
    let Err(failure) = outcome else {
        return ProviderOutcome::Served { granted };
    };
    match failure.fault {
        SourceFault::Lacks => {
            metrics.peer_lacked();
            ProviderOutcome::Lacks(object)
        }
        SourceFault::Busy => {
            metrics.peer_read_failed(true);
            ProviderOutcome::Busy {
                background: !demand,
                granted: failure.granted,
            }
        }
        _ => {
            metrics.peer_read_failed(false);
            ProviderOutcome::Failed
        }
    }
}

/// Writes a complete run to the cache, then takes its flight out of the table. The flight
/// leaves the table before its write is marked over: work that waited for the write and looks
/// again finds the run in the cache, or claims what is missing anew rather than this run again.
async fn settle(job: &FetchJob, permit: Option<Permit>) {
    let broker = &job.broker;
    let flight = &job.flight;
    if flight.reach().is_some() {
        broker.arm_trigger(&job.entry, flight);
    }
    let Some(cache) = broker.cache.clone() else {
        drop(permit);
        job.entry.release(flight);
        flight.end_write(false);
        return;
    };
    let is_guests = job.kind.is_guest();
    let held = if is_guests {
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
        let room = &broker.engine.background_room;
        match room.try_take(flight.len()) {
            // The room bounds what waits for the disk: the place goes back, so the link is never
            // idle for a write.
            Some(room) => {
                drop(permit);
                (Some(room), None)
            }
            // A guest that joined it took it out of the background's places: nothing would bound
            // the bytes of such runs that wait for the disk.
            None if flight.is_demand() => {
                drop(permit);
                broker.stats.count(Read::CacheWritesSkipped, 1);
                job.entry.release(flight);
                flight.end_write(false);
                return;
            }
            // With no room the run keeps its place until it is written: the background fetches no
            // faster than the disk takes runs.
            None => (Some(room.take(flight.len()).await), permit),
        }
    };
    let stored = if flight.begin_write() {
        let object = job.object;
        let first = flight.run().start;
        let run = flight.segments();
        // A blocking thread under a cache-write permit of the run's class: a guest's read never
        // queues behind a write, and a write past its permits waits as a task.
        let lane = if is_guests {
            &broker.engine.guest_writes
        } else {
            &broker.engine.background_writes
        };
        let written = {
            let cache = Arc::clone(&cache);
            let write = move || cache.write_run(&object, first, &run);
            lane.run(&broker.runtime, write).await
        };
        let stored = matches!(written, Some(Ok(())));
        if flight.is_withdrawn() {
            // Whoever withdrew it may have gone meanwhile.
            let run = flight.run();
            let cleared = lane.run(&broker.runtime, move || cache.clear(&object, run));
            if !matches!(cleared.await, Some(Ok(()))) {
                tracing::warn!(object = %object.name, "a withdrawn run's records were not cleared");
            }
        }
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
