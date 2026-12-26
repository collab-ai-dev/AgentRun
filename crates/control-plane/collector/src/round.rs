//! One round of collection of one origin, while this collector holds the origin's tenure.
//!
//! 1. **Tenure.** Claim or renew `collector:<origin>`; a round runs only while the answer names
//!    this collector, and renews the lease every third of it until the round ends.
//! 2. **Condemn.** Finish the origin's unfinished condemnation of this mode, giving up any of
//!    another mode (and an observed one already held for a round), or record a new one: walk the
//!    origin's copies in the order of their keys, from where the last round's walk ended, keep the
//!    objects with a copy older than the minimum age at the walk's start, drop what a record
//!    reaches, and record at most `max_candidates` under the tenure's fence, each with exactly
//!    those copies. A walk that comes to the end starts again at the first key, so what stays
//!    claimed never keeps anything else out.
//! 3. **Deliver.** Ask every admitted incarnation to hold the condemnation, `node_concurrency` at
//!    once; an answer from another incarnation than the one asked counts as none, and a node that
//!    does not answer delays this origin's collection to a later round, nothing else. An answer is
//!    final for its incarnation, so a later round asks only those that have not answered.
//! 4. **Decide.** Ask the store to decide with the answers of exactly the admitted incarnations:
//!    the doomed objects are the candidates no node may still read.
//! 5. **Delete** (`enforce`): ask the incarnations admitted since the decision to hold it too, then
//!    delete the copies the condemnation took of its doomed objects, by the fenced delete, and mark
//!    the condemnation purged. A delete the origin refused is a later round's: its copy is listed
//!    again.
//! 6. **Tell.** Tell every admitted node the latest purged condemnation, so it forgets its record.
//!
//! Once a day a round also walks the whole origin beside the copies the store holds `present`: one
//! that is not there was lost, and the store stops answering it, so the next publication uploads
//! its object again. A walk that fails says nothing.
//!
//! No elapsed time authorizes a delete: only a decision does, and the minimum age is a backstop.
//! A `dry_run` round records its ledger and finishes it at once, telling no node and deleting
//! nothing; an `observe` round runs the protocol, deletes nothing, and keeps its decided
//! condemnation held by the nodes until the next round gives it up.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use agentrun_internal_api::models::{
    Condemnation, CondemnationDecisionRequest, CondemnationMode, CondemnationPurgeRequest,
    CondemnationRecordRequest, CondemnationState, CondemnedObject, NodeCondemnation,
    NodeInstanceKey, ObjectReachQuery, OriginMissingCopies, ReapLeaseClaim,
};
use agentrun_origin::{CopyDeletion, DeleteCandidate, FencedDelete, Origin, Stop, Tenancy};
use parking_lot::Mutex;
use snafu::{IntoError, ResultExt};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::config::CollectionSettings;
use crate::copies::{Walk, condemned_copies};
use crate::error::{CallError, CollectorError, EmptyOriginSnafu, StoreSnafu, TenureLostSnafu};
use crate::metrics::{METRICS, RoundLabel, mode_value};
use crate::nodes::NodeFleet;
use crate::store::{AdmittedNode, ControlStore, REACH_BATCH, tenure_name};
use crate::tenure::{Claimed, Clock, HeldTenure, StoreTenure, TenureKeeper, judge, unix_ms};

/// How often a listing is compared with the store's copies.
const COMPARE_EVERY: Duration = Duration::from_secs(24 * 3600);
/// How long before the listing a copy must have been committed to be missed in it: more than the
/// clocks of the store and of this process may differ by.
const COMPARE_MARGIN: Duration = Duration::from_secs(3600);
/// The most copies one report names.
const MISSING_BATCH: usize = 256;
/// About the most copies one comparison holds before it tells them; the next round's goes on, since
/// a lost copy is not asked for again.
const MISSING_AT_ONCE: usize = 100_000;
/// The most lost copies and artifacts a comparison names in the log.
const NAMED: usize = 100;

/// What a comparison of the store's copies with the origin's found.
#[derive(Clone, Copy, Debug)]
struct Compared {
    /// The copies that were present until it.
    lost: u64,
    /// Whether it read every copy the store holds.
    whole: bool,
}

/// How a round ended.
#[derive(Clone, Debug, PartialEq)]
pub enum RoundOutcome {
    /// Another collector holds the tenure.
    NotHeld { holder: String, fence: u64 },
    /// The answer named this collector, but its lease disagrees with this process's clock.
    Skewed,
    /// No copy is a candidate.
    Idle,
    /// A dry run recorded what it would condemn, and finished it.
    Ledger { candidates: usize },
    /// These incarnations did not answer; the condemnation waits for a later round.
    AwaitingNodes { unanswered: Vec<NodeInstanceKey> },
    /// The store refused the decision (the admitted incarnations moved); a later round asks
    /// again.
    DecisionRefused { code: String },
    /// An observed condemnation is decided; the nodes hold it until the next round.
    Observing,
    /// The doomed copies are gone and the condemnation is purged.
    Purged { deleted: usize },
    /// Some doomed copies are not gone; a later round takes them again.
    DeleteIncomplete { left: usize },
    /// The tenure passed to another holder or a higher fence during the round.
    TenureLost { holder: String, fence: u64 },
}

impl RoundOutcome {
    fn label(&self) -> RoundLabel {
        match self {
            RoundOutcome::NotHeld { .. } | RoundOutcome::Skewed => RoundLabel::NotHeld,
            RoundOutcome::Idle => RoundLabel::Idle,
            RoundOutcome::Ledger { .. } => RoundLabel::Ledger,
            RoundOutcome::AwaitingNodes { .. } => RoundLabel::AwaitingNodes,
            RoundOutcome::DecisionRefused { .. } => RoundLabel::DecisionRefused,
            RoundOutcome::Observing => RoundLabel::Observing,
            RoundOutcome::Purged { .. } => RoundLabel::Purged,
            RoundOutcome::DeleteIncomplete { .. } => RoundLabel::DeleteIncomplete,
            RoundOutcome::TenureLost { .. } => RoundLabel::TenureLost,
        }
    }
}

/// What one round did.
#[derive(Clone, Debug, PartialEq)]
pub struct RoundReport {
    /// How it ended.
    pub outcome: RoundOutcome,
    /// The fence it held, if it held the tenure.
    pub fence: Option<u64>,
    /// The condemnation it worked on.
    pub condemnation: Option<u64>,
    /// When that was recorded, in Unix milliseconds on the store's clock.
    pub recorded_at: Option<i64>,
    /// The condemnations it gave up without deleting.
    pub gave_up: Vec<u64>,
    /// The objects its condemnation took.
    pub candidates: usize,
    /// The objects its decision doomed.
    pub doomed: usize,
    /// The copies it deleted or found gone.
    pub deleted: usize,
    /// The copies the store held present and the origin did not hold, where it compared them.
    pub lost: Option<u64>,
    /// The purged condemnation it told the nodes to forget.
    pub told: Option<u64>,
    /// The nodes that did not take the telling.
    pub tell_failures: usize,
}

impl RoundReport {
    fn new() -> Self {
        RoundReport {
            outcome: RoundOutcome::Idle,
            fence: None,
            condemnation: None,
            recorded_at: None,
            gave_up: Vec::new(),
            candidates: 0,
            doomed: 0,
            deleted: 0,
            lost: None,
            told: None,
            tell_failures: 0,
        }
    }
}

/// The claims each incarnation answered to one condemnation.
#[derive(Debug, Default)]
struct Answers {
    condemnation: u64,
    claims: BTreeMap<(String, String), BTreeSet<String>>,
}

/// The key an incarnation's answer is kept by.
fn answered_by(node: &NodeInstanceKey) -> (String, String) {
    (node.node_id.clone(), node.instance_uid.to_string())
}

/// The collector of one origin: the only deleter from it.
pub struct Collector<S, N> {
    holder: String,
    settings: CollectionSettings,
    origin: Origin,
    store: Arc<S>,
    nodes: Arc<N>,
    clock: Arc<dyn Clock>,
    held: AtomicBool,
    answers: Mutex<Answers>,
    /// The key after which the next walk goes on; none at the first. A restart of the process
    /// starts it again, which costs a walk and nothing else.
    walked: Mutex<Option<String>>,
    /// When the walk began that was last compared with the store's copies.
    compared: Mutex<Option<SystemTime>>,
}

impl<S, N> std::fmt::Debug for Collector<S, N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Collector")
            .field("holder", &self.holder)
            .field("origin", &self.origin.id())
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

impl<S: ControlStore, N: NodeFleet> Collector<S, N> {
    /// The collector `holder` of `origin`, calling `store` and `nodes`, reading `clock`.
    pub fn new(
        holder: String,
        settings: CollectionSettings,
        origin: Origin,
        store: Arc<S>,
        nodes: Arc<N>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Collector {
            holder,
            settings,
            origin,
            store,
            nodes,
            clock,
            held: AtomicBool::new(false),
            answers: Mutex::default(),
            walked: Mutex::default(),
            compared: Mutex::default(),
        }
    }

    /// This collector's holder name.
    pub fn holder(&self) -> &str {
        &self.holder
    }

    /// The origin it collects.
    pub fn origin(&self) -> &Origin {
        &self.origin
    }

    /// The settings it runs with.
    pub fn settings(&self) -> &CollectionSettings {
        &self.settings
    }

    /// Runs one round and counts it.
    pub async fn round(&self) -> Result<RoundReport, CollectorError> {
        METRICS.mode.set(mode_value(self.settings.mode));
        let result = self.run().await;
        let held_now = match &result {
            Ok(report) => {
                METRICS.rounds_total.with(report.outcome.label()).inc();
                self.note(report);
                !matches!(
                    report.outcome,
                    RoundOutcome::NotHeld { .. }
                        | RoundOutcome::Skewed
                        | RoundOutcome::TenureLost { .. }
                )
            }
            Err(CollectorError::TenureLost { .. }) => {
                METRICS.rounds_total.with(RoundLabel::TenureLost).inc();
                false
            }
            Err(_) => {
                METRICS.rounds_total.with(RoundLabel::Failed).inc();
                self.held.load(Ordering::Relaxed)
            }
        };
        let lost = match &result {
            Ok(report) => matches!(report.outcome, RoundOutcome::TenureLost { .. }),
            Err(CollectorError::TenureLost { .. }) => true,
            Err(_) => false,
        };
        let was_held = self.held.swap(held_now, Ordering::Relaxed);
        if lost || (was_held && !held_now) {
            METRICS.tenure_lost_total.inc();
        }
        METRICS.tenure_held.set(i64::from(held_now));
        result
    }

    /// States why nothing was deleted, where a round waits for something.
    fn note(&self, report: &RoundReport) {
        let unanswered = match &report.outcome {
            RoundOutcome::AwaitingNodes { unanswered } => unanswered.len(),
            RoundOutcome::NotHeld { .. }
            | RoundOutcome::Skewed
            | RoundOutcome::TenureLost { .. } => return,
            _ => 0,
        };
        let waits = matches!(
            report.outcome,
            RoundOutcome::AwaitingNodes { .. }
                | RoundOutcome::DecisionRefused { .. }
                | RoundOutcome::DeleteIncomplete { .. }
        );
        let now = unix_ms(self.clock.now());
        let age = report.recorded_at.filter(|_| waits);
        let age = age.map_or(0, |at| now.saturating_sub(at).max(0) / 1000);
        METRICS.condemnation_age_seconds.set(age);
        METRICS
            .unanswered_nodes
            .set(i64::try_from(unanswered).unwrap_or(i64::MAX));
        if matches!(report.outcome, RoundOutcome::Purged { .. }) {
            METRICS.last_purge_timestamp_seconds.set(now / 1000);
        }
    }

    async fn run(&self) -> Result<RoundReport, CollectorError> {
        let name = tenure_name(self.origin.id());
        let ttl = self.settings.lease_ttl();
        let mut report = RoundReport::new();
        let asked = self.clock.now();
        let answer = self
            .store
            .claim_tenure(
                &name,
                ReapLeaseClaim::new(self.holder.clone(), ttl.as_secs()),
            )
            .await
            .context(StoreSnafu {
                step: "the tenure claim",
            })?;
        let held = match judge(&answer, &self.holder, ttl, asked, self.clock.now()) {
            Claimed::Held(held) => held,
            Claimed::Other { holder, fence } => {
                report.outcome = RoundOutcome::NotHeld { holder, fence };
                return Ok(report);
            }
            Claimed::Skewed { remaining } => {
                tracing::warn!(
                    origin = self.origin.id(),
                    ?remaining,
                    asked = ?ttl,
                    "the tenure's lease disagrees with this clock; collecting nothing"
                );
                report.outcome = RoundOutcome::Skewed;
                return Ok(report);
            }
        };
        report.fence = Some(held.fence);
        let keeper = TenureKeeper::start(
            Arc::clone(&self.store),
            name.clone(),
            held.clone(),
            ttl,
            Arc::clone(&self.clock),
        );
        let round = Round {
            collector: self,
            name,
            held,
            keeper,
            report,
            admitted: None,
            latest_purged: None,
            tell_needed: self.settings.mode != CondemnationMode::DryRun,
        };
        round.run().await
    }
}

/// What one walk found.
#[derive(Debug, Default)]
struct Found {
    /// The objects it takes, in the order of their keys.
    candidates: Vec<CondemnedObject>,
    /// The bytes of the copies it takes.
    bytes: u64,
    /// The copies it met.
    copies: u64,
    /// The keys it met that are of no upload, or of one whose time is not known.
    unknown: u64,
    /// The key after which the next walk goes on; none where this one came to the end.
    ended_at: Option<String>,
}

impl Found {
    fn count(&mut self, walk: &Walk<'_>) {
        self.copies += walk.copies();
        self.unknown += walk.skipped();
    }
}

/// The state of one round that holds the tenure.
struct Round<'a, S, N> {
    collector: &'a Collector<S, N>,
    name: String,
    held: HeldTenure,
    keeper: TenureKeeper,
    report: RoundReport,
    admitted: Option<Vec<AdmittedNode>>,
    latest_purged: Option<u64>,
    tell_needed: bool,
}

impl<S: ControlStore, N: NodeFleet> Round<'_, S, N> {
    fn origin(&self) -> &str {
        self.collector.origin.id()
    }

    fn mode(&self) -> CondemnationMode {
        self.collector.settings.mode
    }

    /// Fails the round once the tenure is lost.
    fn check_tenure(&self) -> Result<(), CollectorError> {
        match self.keeper.lost() {
            Some(lost) => TenureLostSnafu {
                origin: self.origin(),
                holder: lost.holder,
                fence: lost.fence,
            }
            .fail(),
            None => Ok(()),
        }
    }

    /// A failed store call: the lost tenure where that is what failed it.
    fn failed(&self, step: &'static str, error: CallError) -> CollectorError {
        match self.check_tenure() {
            Err(lost) => lost,
            Ok(()) => StoreSnafu { step }.into_error(error),
        }
    }

    fn note_purged(&mut self, condemnation: &Condemnation) {
        self.latest_purged = self.latest_purged.max(Some(condemnation.condemnation_id));
    }

    async fn run(mut self) -> Result<RoundReport, CollectorError> {
        let list = self
            .collector
            .store
            .condemnations(self.origin())
            .await
            .map_err(|e| self.failed("the read of the condemnations", e))?;
        let released = list.released;
        let mut current: Option<Condemnation> = None;
        for c in list.condemnations {
            if c.state == CondemnationState::Purged {
                self.note_purged(&c);
                continue;
            }
            let finish = current.is_none()
                && c.mode == self.mode()
                && c.mode != CondemnationMode::DryRun
                && !(c.mode == CondemnationMode::Observe && c.state == CondemnationState::Decided);
            if finish {
                current = Some(c);
            } else {
                self.give_up(&c).await?;
            }
        }
        let condemnation = match current {
            Some(c) => c,
            None => {
                self.compare().await;
                let listed_at = self.collector.clock.now();
                let found = self.walk(listed_at).await?;
                let candidates = found.candidates;
                // A released record whose objects are all shared or gone still has to end.
                let ends_records = self.mode() == CondemnationMode::Enforce && released > 0;
                if candidates.is_empty() && !ends_records {
                    *self.collector.walked.lock() = found.ended_at;
                    self.report.outcome = RoundOutcome::Idle;
                    self.tell().await;
                    return Ok(self.report);
                }
                self.check_tenure()?;
                let request = CondemnationRecordRequest::new(
                    self.held.holder.clone(),
                    self.held.fence,
                    self.mode(),
                    unix_ms(listed_at),
                    candidates,
                );
                let c = self
                    .collector
                    .store
                    .record(self.origin(), request)
                    .await
                    .map_err(|e| self.failed("the condemnation's record", e))?;
                *self.collector.walked.lock() = found.ended_at;
                self.report.candidates = c.candidates.len();
                METRICS.candidates_total.add(c.candidates.len() as u64);
                tracing::info!(
                    origin = self.origin(),
                    condemnation = c.condemnation_id,
                    mode = %c.mode,
                    candidates = c.candidates.len(),
                    copies = found.copies,
                    bytes = found.bytes,
                    "recorded a condemnation"
                );
                c
            }
        };
        self.report.condemnation = Some(condemnation.condemnation_id);
        self.report.recorded_at = Some(condemnation.created_at);
        if self.report.candidates == 0 {
            self.report.candidates = condemnation.candidates.len();
        }
        if condemnation.mode == CondemnationMode::DryRun {
            let candidates = condemnation.candidates.len();
            self.finish_unchanged(&condemnation).await?;
            self.report.outcome = RoundOutcome::Ledger { candidates };
            self.tell().await;
            return Ok(self.report);
        }
        if condemnation.candidates.is_empty() && condemnation.artifacts.is_empty() {
            // The store dropped every candidate: a record reaches each by now.
            self.finish_unchanged(&condemnation).await?;
            self.report.outcome = RoundOutcome::Idle;
            self.tell().await;
            return Ok(self.report);
        }
        let decided = if condemnation.state == CondemnationState::Recorded {
            match self.deliver_and_decide(&condemnation).await? {
                Some(decided) => decided,
                None => {
                    self.tell().await;
                    return Ok(self.report);
                }
            }
        } else {
            condemnation
        };
        self.report.doomed = decided.doomed.len();
        if decided.mode == CondemnationMode::Observe {
            self.report.outcome = RoundOutcome::Observing;
            self.tell().await;
            return Ok(self.report);
        }
        self.delete(&decided).await?;
        if !matches!(self.report.outcome, RoundOutcome::TenureLost { .. }) {
            self.tell().await;
        }
        Ok(self.report)
    }

    /// Compares the store's copies with those the origin holds, once a day. It repairs what a later
    /// publication would reuse, and no round waits for it: one that fails is done again by the
    /// next round.
    async fn compare(&mut self) {
        let began = self.collector.clock.now();
        let due = self.collector.compared.lock().is_none_or(|last| {
            began
                .duration_since(last)
                .is_ok_and(|age| age >= COMPARE_EVERY)
        });
        if !due {
            return;
        }
        match self.find_lost(began).await {
            Ok(found) => {
                if found.whole {
                    *self.collector.compared.lock() = Some(began);
                    METRICS
                        .compared_timestamp_seconds
                        .set(unix_ms(began) / 1000);
                }
                self.report.lost = Some(found.lost);
            }
            Err(error) => tracing::warn!(
                origin = self.origin(),
                error = %error,
                "the store's copies were not compared with the origin's"
            ),
        }
    }

    /// Tells the store the copies it holds present that a walk begun at `began` did not meet, and
    /// names what may lack them. Both sides come in the order of the keys, a page of each at once,
    /// and nothing is told before the walk has ended without an error.
    async fn find_lost(&self, began: SystemTime) -> Result<Compared, CollectorError> {
        let store = &self.collector.store;
        let failed = |e| self.failed("the comparison of the origin's copies", e);
        let before = unix_ms(began.checked_sub(COMPARE_MARGIN).unwrap_or(began));
        let mut walk = Walk::new(&self.collector.origin, None);
        let mut met = walk.next_copy().await?;
        let mut missing = Vec::new();
        let mut after: Option<String> = None;
        let whole = loop {
            self.check_tenure()?;
            let page = store.copies(self.origin(), before, after.as_deref()).await;
            let page = page.map_err(failed)?;
            if walk.copies() == 0 && !page.keys.is_empty() {
                return EmptyOriginSnafu.fail();
            }
            for key in page.keys {
                while met.as_ref().is_some_and(|copy| copy.key < key) {
                    met = walk.next_copy().await?;
                }
                if met.as_ref().is_none_or(|copy| copy.key != key) {
                    missing.push(key);
                }
            }
            after = page.next;
            if after.is_none() || missing.len() >= MISSING_AT_ONCE {
                break after.is_none();
            }
        };
        for copy in missing.iter().take(NAMED) {
            tracing::error!(origin = self.origin(), %copy, "the origin lost a copy");
        }
        let mut lost = 0;
        for batch in missing.chunks(MISSING_BATCH) {
            let request = OriginMissingCopies::new(batch.to_vec());
            let answer = store.missing(self.origin(), request).await;
            let answer = answer.map_err(failed)?;
            METRICS.lost_total.add(answer.lost);
            lost += answer.lost;
        }
        let (mut broken, mut after) = (0, None);
        loop {
            let page = store.lost_artifacts(self.origin(), after.as_deref()).await;
            let page = page.map_err(failed)?;
            for artifact in page.artifacts.iter().take(NAMED.saturating_sub(broken)) {
                tracing::error!(
                    origin = self.origin(),
                    artifact = %artifact.artifact_id,
                    tenant = %artifact.tenant_id,
                    objects = artifact.objects,
                    "an artifact may name copies the origin lost"
                );
            }
            broken += page.artifacts.len();
            after = page.next;
            if after.is_none() {
                break;
            }
        }
        let broken = i64::try_from(broken).unwrap_or(i64::MAX);
        METRICS.artifacts_with_lost_objects.set(broken);
        Ok(Compared { lost, whole })
    }

    /// Gives up an unfinished condemnation without deleting.
    async fn give_up(&mut self, c: &Condemnation) -> Result<(), CollectorError> {
        self.check_tenure()?;
        self.finish_unchanged(c).await?;
        self.report.gave_up.push(c.condemnation_id);
        if c.mode != CondemnationMode::DryRun {
            // The nodes may hold it: they must hear that it is purged, whatever the mode now.
            self.tell_needed = true;
        }
        tracing::info!(
            origin = self.origin(),
            condemnation = c.condemnation_id,
            mode = %c.mode,
            now = %self.mode(),
            "gave up a condemnation without deleting"
        );
        Ok(())
    }

    /// Purges a condemnation with nothing deleted.
    async fn finish_unchanged(&mut self, c: &Condemnation) -> Result<(), CollectorError> {
        let request =
            CondemnationPurgeRequest::new(self.held.holder.clone(), self.held.fence, false);
        let purged = self
            .collector
            .store
            .purge(self.origin(), c.condemnation_id, request)
            .await
            .map_err(|e| self.failed("a condemnation's give-up", e))?;
        self.note_purged(&purged);
        Ok(())
    }

    /// Walks the origin from where the last walk ended until it has `max_candidates`, or to the
    /// end. A walk that began behind the first key and found nothing goes on from there once, so
    /// that a small origin is seen whole in one round.
    async fn walk(&self, listed_at: SystemTime) -> Result<Found, CollectorError> {
        let began = Instant::now();
        let settings = &self.collector.settings;
        let origin = &self.collector.origin;
        let after = self.collector.walked.lock().clone();
        let mut walk = Walk::new(origin, after.as_deref());
        let mut again = after.is_some();
        let mut found = Found::default();
        let mut batch: Vec<(CondemnedObject, u64, String)> = Vec::new();
        loop {
            let object = walk.next_object().await?;
            let ended = object.is_none();
            if let Some(object) = object
                && let Some((taken, bytes)) = object.candidate(listed_at, settings.min_object_age())
            {
                batch.push((taken, bytes, object.last));
            }
            if batch.len() >= REACH_BATCH || (ended && !batch.is_empty()) {
                self.keep_unreached(std::mem::take(&mut batch), &mut found)
                    .await?;
                if found.candidates.len() >= settings.max_candidates {
                    break;
                }
            }
            if ended && again && found.candidates.is_empty() {
                again = false;
                found.count(&walk);
                walk = Walk::new(origin, None);
            } else if ended {
                found.ended_at = None;
                break;
            }
        }
        found.count(&walk);
        METRICS
            .unknown_keys
            .set(i64::try_from(found.unknown).unwrap_or(i64::MAX));
        let taken = i64::try_from(began.elapsed().as_secs()).unwrap_or(i64::MAX);
        METRICS.listing_seconds.set(taken);
        let bytes = i64::try_from(found.bytes).unwrap_or(i64::MAX);
        METRICS.unreached_bytes.set(bytes);
        self.check_tenure()?;
        Ok(found)
    }

    /// Adds to `found` those of `batch` that no record reaches, up to `max_candidates` in all.
    async fn keep_unreached(
        &self,
        batch: Vec<(CondemnedObject, u64, String)>,
        found: &mut Found,
    ) -> Result<(), CollectorError> {
        self.check_tenure()?;
        let names = batch.iter().map(|(object, ..)| object.key.clone());
        let answer = self
            .collector
            .store
            .reached(self.origin(), ObjectReachQuery::new(names.collect()))
            .await
            .map_err(|e| self.failed("a reach question", e))?;
        let reached: BTreeSet<&str> = answer.reached.iter().map(String::as_str).collect();
        let room = self.collector.settings.max_candidates - found.candidates.len();
        let free = batch
            .into_iter()
            .filter(|(object, ..)| !reached.contains(object.key.as_str()));
        for (object, bytes, last) in free.take(room) {
            found.candidates.push(object);
            found.bytes += bytes;
            found.ended_at = Some(last);
        }
        Ok(())
    }

    async fn admitted(&mut self) -> Result<Vec<AdmittedNode>, CallError> {
        if let Some(nodes) = &self.admitted {
            return Ok(nodes.clone());
        }
        let nodes = self.collector.store.admitted_nodes().await?;
        self.admitted = Some(nodes.clone());
        Ok(nodes)
    }

    /// Asks each of `nodes` that has not answered yet to hold `c`; answers what they claim, all
    /// answers so far taken together, or the incarnations that did not answer.
    async fn ask(
        &self,
        c: &Condemnation,
        nodes: &[AdmittedNode],
    ) -> Result<BTreeSet<String>, Vec<NodeInstanceKey>> {
        let asked: Vec<AdmittedNode> = {
            let mut answers = self.collector.answers.lock();
            if answers.condemnation != c.condemnation_id {
                *answers = Answers {
                    condemnation: c.condemnation_id,
                    claims: BTreeMap::new(),
                };
            }
            nodes
                .iter()
                .filter(|node| !answers.claims.contains_key(&answered_by(&node.instance)))
                .cloned()
                .collect()
        };
        let body = Arc::new(NodeCondemnation::new(c.mode, c.candidates.clone()));
        let limit = Arc::new(Semaphore::new(self.collector.settings.node_concurrency));
        let timeout = self.collector.settings.call_timeout();
        let mut tasks = JoinSet::new();
        for node in asked {
            let fleet = Arc::clone(&self.collector.nodes);
            let body = Arc::clone(&body);
            let limit = Arc::clone(&limit);
            let origin = self.origin().to_owned();
            let id = c.condemnation_id;
            tasks.spawn(async move {
                let _permit = limit.acquire_owned().await;
                let answer = tokio::time::timeout(timeout, fleet.hold(&node, &origin, id, &body))
                    .await
                    .unwrap_or_else(|_| {
                        Err(CallError::timed_out("a condemnation's delivery", timeout))
                    });
                (node, answer)
            });
        }
        let candidates: BTreeSet<&str> = c.candidates.iter().map(|c| c.key.as_str()).collect();
        while let Some(joined) = tasks.join_next().await {
            let Ok((node, answer)) = joined else {
                continue;
            };
            match answer {
                Ok(ack) if ack.instance == node.instance => {
                    let mut claims: BTreeSet<String> = ack.claimed.into_iter().collect();
                    claims.retain(|key| candidates.contains(key.as_str()));
                    let mut answers = self.collector.answers.lock();
                    answers.claims.insert(answered_by(&node.instance), claims);
                }
                Ok(ack) => tracing::warn!(
                    node = %node.instance.node_id,
                    asked = %node.instance.instance_uid,
                    answered = %ack.instance.instance_uid,
                    "another incarnation answered the condemnation; it counts as none"
                ),
                Err(error) => tracing::warn!(
                    node = %node.instance.node_id,
                    instance = %node.instance.instance_uid,
                    error = %error,
                    "a node did not take the condemnation"
                ),
            }
        }
        let answers = self.collector.answers.lock();
        let mut claimed = BTreeSet::new();
        let mut unanswered = Vec::new();
        for node in nodes {
            match answers.claims.get(&answered_by(&node.instance)) {
                Some(claims) => claimed.extend(claims.iter().cloned()),
                None => unanswered.push(node.instance.clone()),
            }
        }
        if unanswered.is_empty() {
            Ok(claimed)
        } else {
            Err(unanswered)
        }
    }

    /// Delivers a recorded condemnation and decides it; `None` when the round must wait.
    async fn deliver_and_decide(
        &mut self,
        c: &Condemnation,
    ) -> Result<Option<Condemnation>, CollectorError> {
        self.check_tenure()?;
        self.admitted = None;
        // One that takes no object, only released records, is no node's concern.
        let nodes = if c.candidates.is_empty() {
            Vec::new()
        } else {
            self.admitted()
                .await
                .map_err(|e| self.failed("the read of the admitted nodes", e))?
        };
        let claimed = match self.ask(c, &nodes).await {
            Ok(claimed) => claimed,
            Err(unanswered) => {
                self.report.outcome = RoundOutcome::AwaitingNodes { unanswered };
                return Ok(None);
            }
        };
        self.check_tenure()?;
        let request = CondemnationDecisionRequest::new(
            self.held.holder.clone(),
            self.held.fence,
            nodes.iter().map(|node| node.instance.clone()).collect(),
            claimed.into_iter().collect(),
        );
        match self
            .collector
            .store
            .decide(self.origin(), c.condemnation_id, request)
            .await
        {
            Ok(decided) => {
                METRICS.doomed_total.add(decided.doomed.len() as u64);
                tracing::info!(
                    origin = self.origin(),
                    condemnation = decided.condemnation_id,
                    doomed = decided.doomed.len(),
                    kept = decided
                        .candidates
                        .len()
                        .saturating_sub(decided.doomed.len()),
                    "decided a condemnation"
                );
                Ok(Some(decided))
            }
            Err(error) => {
                self.check_tenure()?;
                match error.refusal_code() {
                    Some(code) => {
                        tracing::info!(
                            origin = self.origin(),
                            condemnation = c.condemnation_id,
                            error = %error,
                            "the store refused the decision; a later round asks again"
                        );
                        self.report.outcome = RoundOutcome::DecisionRefused {
                            code: code.to_owned(),
                        };
                        Ok(None)
                    }
                    None => Err(self.failed("the condemnation's decision", error)),
                }
            }
        }
    }

    /// What the incarnations admitted since the decision claim of a decided condemnation, each
    /// asked to hold it first; `None` when one does not answer. A node that registers after this
    /// read has the condemnation with its registration, so every admitted node holds it before the
    /// first delete.
    async fn admitted_since(
        &mut self,
        c: &Condemnation,
    ) -> Result<Option<BTreeSet<String>>, CollectorError> {
        if c.doomed.is_empty() {
            return Ok(Some(BTreeSet::new()));
        }
        self.check_tenure()?;
        self.admitted = None;
        let mut nodes = self
            .admitted()
            .await
            .map_err(|e| self.failed("the second read of the admitted nodes", e))?;
        nodes.retain(|node| !c.acknowledged.contains(&node.instance));
        match self.ask(c, &nodes).await {
            Ok(claimed) => Ok(Some(claimed)),
            Err(unanswered) => {
                self.report.outcome = RoundOutcome::AwaitingNodes { unanswered };
                Ok(None)
            }
        }
    }

    /// Deletes the copies a decided enforce condemnation took of its doomed objects, then purges
    /// it. An object a node admitted since claims is left out: its copies' rows stay deleted, and
    /// a later round deletes them once the node lets go.
    async fn delete(&mut self, c: &Condemnation) -> Result<(), CollectorError> {
        let origin = &self.collector.origin;
        let Some(late) = self.admitted_since(c).await? else {
            return Ok(());
        };
        let taken = condemned_copies(c, &late);
        self.check_tenure()?;
        let ttl = self.collector.settings.lease_ttl();
        let tenure = StoreTenure::new(
            Arc::clone(&self.collector.store),
            self.name.clone(),
            self.held.holder.clone(),
            ttl,
        );
        let ours = Tenancy {
            holder: self.held.holder.clone(),
            fence: self.held.fence,
            ttl,
        };
        let candidates = taken
            .into_iter()
            .map(|copy| DeleteCandidate { copy, tag: None })
            .collect();
        let deletion = FencedDelete::new(
            origin,
            &tenure,
            ours,
            self.collector.settings.delete_concurrency,
        )
        .run(candidates)
        .await;
        let mut gone = 0;
        let mut left = 0;
        for (copy, outcome) in &deletion.outcomes {
            if outcome.is_gone() {
                gone += 1;
                continue;
            }
            left += 1;
            match outcome {
                CopyDeletion::Failed(error) => {
                    tracing::warn!(origin = origin.id(), copy = %copy, error = %error, "a delete failed");
                }
                CopyDeletion::NotDeleted => {
                    tracing::warn!(origin = origin.id(), copy = %copy, "a conditional delete did not match");
                }
                _ => {}
            }
        }
        self.report.deleted = gone;
        METRICS.deleted_total.add(gone as u64);
        let stopped = deletion.stopped.is_some();
        match deletion.stopped {
            Some(Stop::Superseded { holder, fence }) => {
                tracing::warn!(origin = origin.id(), %holder, fence, "the tenure passed; deleting nothing more");
                self.report.outcome = RoundOutcome::TenureLost { holder, fence };
                return Ok(());
            }
            Some(Stop::LeaseShort { left: lease_left }) => {
                tracing::warn!(
                    origin = origin.id(),
                    ?lease_left,
                    "the lease ran short; deleting nothing more"
                );
            }
            Some(Stop::Unreadable(error)) => {
                tracing::warn!(origin = origin.id(), error = %error, "the tenure could not be read; deleting nothing more");
            }
            None => {}
        }
        if stopped {
            self.report.outcome = RoundOutcome::DeleteIncomplete { left };
            return Ok(());
        }
        self.check_tenure()?;
        let request =
            CondemnationPurgeRequest::new(self.held.holder.clone(), self.held.fence, true);
        let purged = self
            .collector
            .store
            .purge(self.origin(), c.condemnation_id, request)
            .await
            .map_err(|e| self.failed("the condemnation's purge", e))?;
        self.note_purged(&purged);
        tracing::info!(
            origin = origin.id(),
            condemnation = c.condemnation_id,
            deleted = gone,
            "purged a condemnation"
        );
        self.report.outcome = if left > 0 {
            RoundOutcome::DeleteIncomplete { left }
        } else {
            RoundOutcome::Purged { deleted: gone }
        };
        Ok(())
    }

    /// Tells every admitted node the latest purged condemnation, best effort.
    async fn tell(&mut self) {
        let Some(id) = self.latest_purged else {
            return;
        };
        if !self.tell_needed {
            return;
        }
        let nodes = match self.admitted().await {
            Ok(nodes) => nodes,
            Err(error) => {
                tracing::warn!(origin = self.origin(), error = %error, "cannot read the nodes to tell");
                return;
            }
        };
        let limit = Arc::new(Semaphore::new(self.collector.settings.node_concurrency));
        let timeout = self.collector.settings.call_timeout();
        let mut tasks = JoinSet::new();
        for node in nodes {
            let fleet = Arc::clone(&self.collector.nodes);
            let limit = Arc::clone(&limit);
            let origin = self.origin().to_owned();
            tasks.spawn(async move {
                let _permit = limit.acquire_owned().await;
                let told = tokio::time::timeout(timeout, fleet.forget(&node, &origin, id)).await;
                (node, matches!(told, Ok(Ok(()))))
            });
        }
        let mut failures = 0;
        while let Some(joined) = tasks.join_next().await {
            match joined {
                Ok((_, true)) => {}
                Ok((node, false)) => {
                    failures += 1;
                    tracing::debug!(node = %node.instance.node_id, condemnation = id, "a node did not take the release");
                }
                Err(_) => failures += 1,
            }
        }
        self.report.told = Some(id);
        self.report.tell_failures = failures;
    }
}
