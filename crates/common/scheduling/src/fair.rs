//! The fair scheduler: which queued create may compete next.
//!
//! Tenants with something queued are filed in one ordered set by their [`FairKey`]: tenants below
//! a guaranteed share first, largest deficit first; then the lowest weighted dominant share; ties
//! by the earliest arrival a decision may admit, then by tenant ID. A decision reads the set best
//! first and stops at the first tenant with an entry the room holds, so its cost follows what
//! changed rather than the number of tenants. A tenant at its admitted or running limit is not
//! filed. A tenant is filed again when its usage or its queue changes, and every tenant when the
//! capacity changes.
//!
//! A round costs what changed since the last one: the tenants that reached their running limit
//! with creates queued, the creates larger than every node and the sum of the charges no report
//! shows are kept as they change, never looked for. The kept sums are derived from the charges;
//! one found wrong is made again from them ([`FairScheduler::rebuild`]).
//!
//! Each tenant's queue is in arrival order; a create requeued after a refusal returns to its
//! place. When the head does not fit, the first entry within [`FIT_SCAN_LIMIT`] after it that
//! fits is admitted instead: a head that no room holds stops no request behind it, and nothing
//! holds room back for it.
//!
//! [`FairScheduler::decide_by_scan`] is the reference decision: it compares every tenant from
//! scratch. Every decision of the filed order equals it.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_identity::{OperationId, TenantId};
use snafu::OptionExt;

use crate::error::{Result, UnknownOperationSnafu, invalid};
use crate::fairness::{
    FIT_SCAN_LIMIT, FairKey, FairShare, TenantLoad, TenantStanding, TenantTerms,
};
use crate::grant::AdmissionGrant;
use crate::operation::{ChargeEvent, ChargePhase};
use crate::resource::ResourceVector;
use crate::turn::Round;
use crate::value::{DomainId, UnixMs};

/// A create waiting for an admission grant.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct QueuedCreate {
    /// The operation.
    pub operation: OperationId,
    /// The tenant charged.
    pub tenant: TenantId,
    /// When the API server received it; the tenant's queue is in this order.
    pub arrival: UnixMs,
    /// The original request deadline.
    pub not_after: UnixMs,
    /// The placement domain.
    pub domain: DomainId,
    /// The resources the create needs.
    pub request: ResourceVector,
}

/// Why the fair scheduler does not queue a create.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EnqueueRefusal {
    /// The tenant has `max_queued_operations` queued: `429`.
    QueueFull,
    /// The tenant is at its running limit: `429 quota_exceeded`.
    RunningLimit,
    /// The request is larger than every live node: `unsupported_combination`.
    LargerThanEveryNode,
}

/// The decision of one admission: the tenant and the operation that may compete next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Decision {
    /// The tenant.
    pub tenant: TenantId,
    /// The operation.
    pub operation: OperationId,
}

/// What a round of the fair scheduler decided.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoundGrants {
    /// The grants, in the order they were issued.
    pub grants: Vec<AdmissionGrant>,
    /// Queued creates of tenants at their running limit, ended `quota_exceeded`.
    pub quota_exceeded: Vec<OperationId>,
    /// Queued creates larger than every live node, ended `unsupported_combination`.
    pub unsupported: Vec<OperationId>,
}

/// What a cancel found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CancelOutcome {
    /// The create was queued: it left the queue.
    LeftQueue,
    /// The create held an `admitted` charge and was not sent: the charge left.
    ChargeReleased,
    /// The create holds a charge a node answer must end; it stays.
    ChargeHeld(ChargePhase),
    /// The scheduler does not hold the operation.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    create: QueuedCreate,
    /// The last grant, so a readmission raises its generation.
    grant: Option<AdmissionGrant>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Charge {
    phase: ChargePhase,
    entry: Entry,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct TenantBook {
    terms: TenantTerms,
    /// Usage the live reports show.
    observed: ResourceVector,
    /// Sandboxes the live reports show.
    observed_running: u32,
    /// The sum of this replica's local charges.
    charged: ResourceVector,
    /// Charges in the `admitted` phase.
    admitted: u32,
    /// Charges in the `creating` phase: sandboxes no report shows yet.
    creating: u32,
    queue: BTreeMap<(UnixMs, OperationId), Entry>,
    /// The key the tenant is filed under, where it is filed.
    filed: Option<FairKey>,
}

impl TenantBook {
    fn usage(&self) -> Result<ResourceVector> {
        self.observed.checked_add(&self.charged)
    }

    fn load(&self) -> TenantLoad {
        TenantLoad {
            queued: u32::try_from(self.queue.len()).unwrap_or(u32::MAX),
            running: self.observed_running,
            under_way: self.admitted.saturating_add(self.creating),
        }
    }

    fn is_idle(&self) -> bool {
        self.queue.is_empty()
            && self.charged.is_zero()
            && self.admitted == 0
            && self.creating == 0
            && self.observed.is_zero()
            && self.observed_running == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Queued(TenantId, UnixMs),
    Charged(TenantId),
}

/// The fair scheduler of one replica's domain: tenants' terms, usage and local charges, their
/// queues in arrival order, and the filed order its decisions read.
#[derive(Clone, Debug, Default)]
pub struct FairScheduler {
    capacity: ResourceVector,
    bound: Option<ResourceVector>,
    tenants: BTreeMap<TenantId, TenantBook>,
    charges: BTreeMap<OperationId, Charge>,
    places: BTreeMap<OperationId, Place>,
    filed: BTreeSet<FairKey>,
    queued: usize,
    /// Tenants at their running limit with creates still queued: the next round ends those.
    limited: BTreeSet<TenantId>,
    /// Creates queued again after the bound shrank below them: the next round ends those.
    oversized: BTreeSet<OperationId>,
    /// How many charges are in each phase, in the order of [`ChargePhase`].
    phases: [usize; 3],
    /// The sum of the `admitted` and `creating` charges of every tenant.
    unreported: ResourceVector,
    /// Tenants whose terms, load or usage moved since they were last taken.
    moved: BTreeSet<TenantId>,
}

/// Whether a charge in `phase` is part of what this replica admitted that no report shows.
fn is_unreported(phase: ChargePhase) -> bool {
    matches!(phase, ChargePhase::Admitted | ChargePhase::Creating)
}

impl FairScheduler {
    /// An empty scheduler: no capacity, no tenant.
    pub fn new() -> Self {
        FairScheduler::default()
    }

    /// Installs a tenant's terms; the tenant is filed again.
    pub fn set_terms(&mut self, tenant: TenantId, terms: TenantTerms) -> Result<()> {
        let terms = terms.validate()?;
        self.tenants.entry(tenant).or_default().terms = terms;
        self.refile(tenant)
    }

    /// A tenant's terms; the defaults for a tenant with none installed.
    pub fn terms(&self, tenant: TenantId) -> TenantTerms {
        self.tenants
            .get(&tenant)
            .map_or_else(TenantTerms::default, |book| book.terms)
    }

    /// The live capacity shares divide by; every tenant is filed again when it changes.
    pub fn set_capacity(&mut self, capacity: ResourceVector) -> Result<()> {
        if capacity == self.capacity {
            return Ok(());
        }
        self.capacity = capacity;
        self.refile_all()
    }

    /// Files every tenant again. One whose sums do not add up is filed nowhere and stops no
    /// other; the first such error comes back.
    fn refile_all(&mut self) -> Result<()> {
        let tenants: Vec<TenantId> = self.tenants.keys().copied().collect();
        let mut ended = Ok(());
        for tenant in tenants {
            ended = ended.and(self.refile(tenant));
        }
        ended
    }

    /// The live capacity.
    pub fn capacity(&self) -> &ResourceVector {
        &self.capacity
    }

    /// The most of each resource one live node holds; `None` while no node is live. A bound
    /// that shrank withdraws every queued create it no longer holds, which the answer lists.
    pub fn set_bound(&mut self, bound: Option<ResourceVector>) -> Vec<OperationId> {
        let shrank = match (&self.bound, &bound) {
            (Some(old), Some(new)) => !old.fits_in(new),
            (None, Some(_)) => true,
            (_, None) => false,
        };
        self.bound = bound;
        if !shrank {
            // A bound that grew may hold again what waited for its end.
            let bound = self.bound.as_ref();
            let held: Vec<OperationId> = self
                .oversized
                .iter()
                .filter(|operation| {
                    self.queued_entry(**operation).is_ok_and(|entry| {
                        bound.is_none_or(|bound| entry.create.request.fits_in(bound))
                    })
                })
                .copied()
                .collect();
            for operation in held {
                self.oversized.remove(&operation);
            }
            return Vec::new();
        }
        let Some(bound) = self.bound.clone() else {
            return Vec::new();
        };
        let withdrawn: Vec<OperationId> = self
            .tenants
            .values()
            .flat_map(|book| book.queue.values())
            .filter(|entry| !entry.create.request.fits_in(&bound))
            .map(|entry| entry.create.operation)
            .collect();
        for operation in &withdrawn {
            // Each was found queued just above.
            if let Ok(entry) = self.take_queued(*operation) {
                self.forget_if_idle(entry.create.tenant);
            }
        }
        withdrawn
    }

    /// Replaces one tenant's observed usage and running sandboxes; the tenant is filed again
    /// where they changed.
    pub fn observe(&mut self, tenant: TenantId, usage: ResourceVector, running: u32) -> Result<()> {
        let book = self.tenants.entry(tenant).or_default();
        if book.observed == usage && book.observed_running == running {
            return Ok(());
        }
        book.observed = usage;
        book.observed_running = running;
        self.refile(tenant)
    }

    /// Replaces every tenant's observed usage: a tenant `observed` does not name has none.
    pub fn observe_all(
        &mut self,
        observed: &BTreeMap<TenantId, (ResourceVector, u32)>,
    ) -> Result<()> {
        let absent: Vec<TenantId> = self
            .tenants
            .iter()
            .filter(|(tenant, book)| {
                !observed.contains_key(tenant)
                    && (!book.observed.is_zero() || book.observed_running != 0)
            })
            .map(|(tenant, _)| *tenant)
            .collect();
        for tenant in absent {
            self.observe(tenant, ResourceVector::new(), 0)?;
        }
        for (tenant, (usage, running)) in observed {
            self.observe(*tenant, usage.clone(), *running)?;
        }
        Ok(())
    }

    /// Where a tenant's load stands against its terms.
    pub fn standing(&self, tenant: TenantId) -> TenantStanding {
        let terms = self.terms(tenant);
        terms.standing(self.load(tenant))
    }

    /// A tenant's counts of queued and admitted operations and running sandboxes.
    pub fn load(&self, tenant: TenantId) -> TenantLoad {
        self.tenants
            .get(&tenant)
            .map_or_else(TenantLoad::default, TenantBook::load)
    }

    /// A tenant's usage: what live reports show plus this replica's local charges.
    pub fn usage(&self, tenant: TenantId) -> Result<ResourceVector> {
        self.tenants
            .get(&tenant)
            .map_or_else(|| Ok(ResourceVector::new()), TenantBook::usage)
    }

    /// The tenant's fair share now.
    pub fn share(&self, tenant: TenantId) -> Result<FairShare> {
        let terms = self.terms(tenant);
        Ok(FairShare::of(
            &self.usage(tenant)?,
            &self.capacity,
            terms.weight,
        ))
    }

    /// How many creates are queued.
    pub fn queued(&self) -> usize {
        self.queued
    }

    /// Whether the scheduler holds the operation, queued or charged.
    pub fn holds(&self, operation: OperationId) -> bool {
        self.places.contains_key(&operation)
    }

    /// The phase of an operation's local charge, where it holds one.
    pub fn charge_phase(&self, operation: OperationId) -> Option<ChargePhase> {
        self.charges.get(&operation).map(|charge| charge.phase)
    }

    /// How many charges are in `phase`.
    pub fn charges_in(&self, phase: ChargePhase) -> usize {
        self.phases[phase as usize]
    }

    /// The sum of the `admitted` and `creating` charges: what this replica has admitted that no
    /// report shows yet. A round's room is the live headroom less this.
    pub fn unreported_charges(&self) -> &ResourceVector {
        &self.unreported
    }

    /// [`FairScheduler::unreported_charges`] added up from the charges: what the kept sum always
    /// equals.
    pub fn unreported_by_scan(&self) -> Result<ResourceVector> {
        self.charges
            .values()
            .filter(|charge| is_unreported(charge.phase))
            .try_fold(ResourceVector::new(), |sum, charge| {
                sum.checked_add(&charge.entry.create.request)
            })
    }

    /// Makes every sum the scheduler keeps again from the charges it holds, and files every
    /// tenant again. The charges and the queues are the state; everything else follows from them.
    pub fn rebuild(&mut self) -> Result<()> {
        self.unreported = self.unreported_by_scan()?;
        for book in self.tenants.values_mut() {
            book.charged = ResourceVector::new();
            book.admitted = 0;
            book.creating = 0;
        }
        self.phases = [0; 3];
        for charge in self.charges.values() {
            let create = &charge.entry.create;
            let book = self.tenants.entry(create.tenant).or_default();
            book.charged.checked_add_assign(&create.request)?;
            count_phase(&mut self.phases, book, charge.phase, true);
        }
        self.refile_all()
    }

    /// Queues a create behind the tenant's queue at its arrival.
    pub fn enqueue(&mut self, create: QueuedCreate) -> Result<Option<EnqueueRefusal>> {
        if self.places.contains_key(&create.operation) {
            return invalid("queued create", "the operation is already held");
        }
        if create.request.is_zero() {
            return invalid("queued create", "the request asks for nothing");
        }
        if let Err(refusal) = self.terms(create.tenant).admits(self.load(create.tenant)) {
            return Ok(Some(refusal));
        }
        if let Some(bound) = &self.bound
            && !create.request.fits_in(bound)
        {
            return Ok(Some(EnqueueRefusal::LargerThanEveryNode));
        }
        self.put_queued(Entry {
            create,
            grant: None,
        })?;
        Ok(None)
    }

    fn put_queued(&mut self, entry: Entry) -> Result<()> {
        let tenant = entry.create.tenant;
        let arrival = entry.create.arrival;
        let operation = entry.create.operation;
        if let Some(bound) = &self.bound
            && !entry.create.request.fits_in(bound)
        {
            self.oversized.insert(operation);
        }
        self.tenants
            .entry(tenant)
            .or_default()
            .queue
            .insert((arrival, operation), entry);
        self.places
            .insert(operation, Place::Queued(tenant, arrival));
        self.queued += 1;
        self.refile(tenant)
    }

    fn take_queued(&mut self, operation: OperationId) -> Result<Entry> {
        let Some(Place::Queued(tenant, arrival)) = self.places.get(&operation).copied() else {
            return UnknownOperationSnafu {
                what: "queued create",
            }
            .fail();
        };
        let entry = self
            .tenants
            .get_mut(&tenant)
            .and_then(|book| book.queue.remove(&(arrival, operation)))
            .context(UnknownOperationSnafu {
                what: "queued create",
            })?;
        self.places.remove(&operation);
        self.oversized.remove(&operation);
        self.queued -= 1;
        self.refile(tenant)?;
        Ok(entry)
    }

    /// Cancels an operation: a queued create leaves the queue, an `admitted` charge not sent
    /// leaves; a charge a node answer must end stays.
    pub fn cancel(&mut self, operation: OperationId) -> Result<CancelOutcome> {
        match self.places.get(&operation).copied() {
            None => Ok(CancelOutcome::Unknown),
            Some(Place::Queued(..)) => {
                let entry = self.take_queued(operation)?;
                self.forget_if_idle(entry.create.tenant);
                Ok(CancelOutcome::LeftQueue)
            }
            Some(Place::Charged(_)) => {
                let phase = self
                    .charge_phase(operation)
                    .context(UnknownOperationSnafu {
                        what: "charged operation",
                    })?;
                if phase == ChargePhase::Admitted {
                    self.charge(operation, ChargeEvent::CancelledBeforeDispatch)?;
                    Ok(CancelOutcome::ChargeReleased)
                } else {
                    Ok(CancelOutcome::ChargeHeld(phase))
                }
            }
        }
    }

    /// Drops a tenant's book once it holds nothing and its terms are the defaults, so a
    /// tenant that comes and goes leaves no state behind.
    fn forget_if_idle(&mut self, tenant: TenantId) {
        if self.tenants.get(&tenant).is_some_and(|book| {
            book.is_idle() && book.terms == TenantTerms::default() && book.filed.is_none()
        }) {
            self.tenants.remove(&tenant);
        }
    }

    /// Moves an operation's local charge by `event`; a charge that leaves forgets the operation.
    /// Answers the phase after the event.
    pub fn charge(
        &mut self,
        operation: OperationId,
        event: ChargeEvent,
    ) -> Result<Option<ChargePhase>> {
        let charge = self
            .charges
            .get(&operation)
            .context(UnknownOperationSnafu {
                what: "charged operation",
            })?;
        let before = charge.phase;
        let after = before.on(event)?;
        let tenant = charge.entry.create.tenant;
        let request = charge.entry.create.request.clone();
        let book = self.tenants.entry(tenant).or_default();
        count_phase(&mut self.phases, book, before, false);
        let mut sums_hold = true;
        match after {
            Some(phase) => {
                count_phase(&mut self.phases, book, phase, true);
                if let Some(charge) = self.charges.get_mut(&operation) {
                    charge.phase = phase;
                }
            }
            None => {
                sums_hold &= book.charged.checked_sub_assign(&request).is_ok();
                self.charges.remove(&operation);
                self.places.remove(&operation);
            }
        }
        sums_hold &= match (is_unreported(before), after.is_some_and(is_unreported)) {
            (true, false) => self.unreported.checked_sub_assign(&request).is_ok(),
            (false, true) => self.unreported.checked_add_assign(&request).is_ok(),
            _ => true,
        };
        if sums_hold {
            self.refile(tenant)?;
        } else {
            self.rebuild()?;
        }
        if after.is_none() {
            self.forget_if_idle(tenant);
        }
        Ok(after)
    }

    /// Returns a charged operation to its place in its tenant's queue: its charge leaves, and
    /// its next grant raises the generation. A create a node accepted returns only once the
    /// node failed it (its `creating` charge leaves as its report will show).
    pub fn requeue(&mut self, operation: OperationId) -> Result<()> {
        let charge = self
            .charges
            .get(&operation)
            .context(UnknownOperationSnafu {
                what: "charged operation",
            })?;
        let entry = charge.entry.clone();
        let event = match charge.phase {
            ChargePhase::Creating => ChargeEvent::ReportReached,
            ChargePhase::Admitted | ChargePhase::Indeterminate => ChargeEvent::Refused,
        };
        self.charge(operation, event)?;
        self.put_queued(entry)
    }

    /// Returns to its tenant's queue an operation whose charge already left: a create a node took
    /// whose report reached the node's capacity before the node failed it. Its next grant raises
    /// `last`, the grant of the attempt that failed.
    pub fn requeue_reported(
        &mut self,
        create: QueuedCreate,
        last: Option<AdmissionGrant>,
    ) -> Result<()> {
        if self.places.contains_key(&create.operation) {
            return invalid("requeued create", "the operation is already held");
        }
        self.put_queued(Entry {
            create,
            grant: last,
        })
    }

    /// Admits a queued operation: it leaves the queue with an `admitted` charge, and the grant
    /// is its first, or the next of its last.
    pub fn admit(&mut self, operation: OperationId) -> Result<AdmissionGrant> {
        // Everything that can fail is worked out before anything changes, so an error leaves no
        // charge without a request and no request without its count.
        let entry = self.queued_entry(operation)?;
        let request = entry.create.request.clone();
        let tenant = entry.create.tenant;
        let grant = match &entry.grant {
            Some(previous) => previous.readmit()?,
            None => AdmissionGrant::first(
                entry.create.operation,
                entry.create.tenant,
                entry.create.not_after,
                entry.create.domain.clone(),
            ),
        };
        let charged = self.tenants.get(&tenant).map_or_else(
            || Ok(request.clone()),
            |book| book.charged.checked_add(&request),
        )?;
        let unreported = self.unreported.checked_add(&request)?;
        let mut entry = self.take_queued(operation)?;
        entry.grant = Some(grant.clone());
        let book = self.tenants.entry(tenant).or_default();
        book.charged = charged;
        self.unreported = unreported;
        count_phase(&mut self.phases, book, ChargePhase::Admitted, true);
        self.charges.insert(
            operation,
            Charge {
                phase: ChargePhase::Admitted,
                entry,
            },
        );
        self.places.insert(operation, Place::Charged(tenant));
        self.refile(tenant)?;
        Ok(grant)
    }

    fn queued_entry(&self, operation: OperationId) -> Result<&Entry> {
        match self.places.get(&operation) {
            Some(Place::Queued(tenant, arrival)) => self
                .tenants
                .get(tenant)
                .and_then(|book| book.queue.get(&(*arrival, operation))),
            _ => None,
        }
        .context(UnknownOperationSnafu {
            what: "queued create",
        })
    }

    /// The next decision for `room`, read from the filed order.
    pub fn decide(&self, room: &ResourceVector) -> Result<Option<Decision>> {
        for key in &self.filed {
            let Some(book) = self.tenants.get(&key.tenant) else {
                continue;
            };
            let usage = book.usage()?;
            if let Some(operation) = admissible(book, &usage, &self.capacity, room) {
                return Ok(Some(Decision {
                    tenant: key.tenant,
                    operation,
                }));
            }
        }
        Ok(None)
    }

    /// The reference decision for `room`: every tenant with a queue is compared from scratch,
    /// with no filed state. [`FairScheduler::decide`] always equals it.
    pub fn decide_by_scan(&self, room: &ResourceVector) -> Result<Option<Decision>> {
        let mut keys = Vec::with_capacity(self.tenants.len());
        for (tenant, book) in &self.tenants {
            let Some(((arrival, _), _)) = book.queue.first_key_value() else {
                continue;
            };
            if book.terms.standing(book.load()) != TenantStanding::Open {
                continue;
            }
            let usage = book.usage()?;
            let share = FairShare::of(&usage, &self.capacity, book.terms.weight);
            keys.push((
                FairKey::new(&share, book.terms.guaranteed_share, *arrival, *tenant),
                usage,
            ));
        }
        keys.sort_by_key(|(key, _)| *key);
        for (key, usage) in keys {
            let Some(book) = self.tenants.get(&key.tenant) else {
                continue;
            };
            // The window is scanned here without the shared helper: the reference checks the
            // filed order and the scan alike.
            for entry in book.queue.values().take(1 + FIT_SCAN_LIMIT) {
                let request = &entry.create.request;
                if request.fits_in(room)
                    && let Ok(with_it) = usage.checked_add(request)
                    && book.terms.within_max_share(&with_it, &self.capacity)
                {
                    return Ok(Some(Decision {
                        tenant: key.tenant,
                        operation: entry.create.operation,
                    }));
                }
            }
        }
        Ok(None)
    }

    /// One round: withdraws what no live node holds, admits until the round's room is spent, then
    /// ends the queued creates of tenants at their running limit, also of those that reached it
    /// in this round.
    ///
    /// What it decided before an error stands and comes back beside it: a grant holds its charge,
    /// so one that is not carried out would hold it until its create's deadline.
    pub fn round(&mut self, round: &mut Round) -> (RoundGrants, Result<()>) {
        let mut out = RoundGrants::default();
        let ended = self.fill(round, &mut out);
        (out, ended)
    }

    fn fill(&mut self, round: &mut Round, out: &mut RoundGrants) -> Result<()> {
        for operation in std::mem::take(&mut self.oversized) {
            let entry = self.take_queued(operation)?;
            self.forget_if_idle(entry.create.tenant);
            out.unsupported.push(operation);
        }
        while let Some(decision) = self.decide(round.room())? {
            let request = &self.queued_entry(decision.operation)?.create.request;
            if !round.try_admit(request) {
                // `decide` only answers entries the room holds.
                break;
            }
            match self.admit(decision.operation) {
                Ok(grant) => out.grants.push(grant),
                Err(error) => {
                    // The charge may be there already.
                    out.grants.extend(self.grant_held(decision.operation));
                    return Err(error);
                }
            }
        }
        for tenant in std::mem::take(&mut self.limited) {
            let operations: Vec<OperationId> = self
                .tenants
                .get(&tenant)
                .map(|book| book.queue.keys().map(|(_, op)| *op).collect())
                .unwrap_or_default();
            for operation in operations {
                self.take_queued(operation)?;
                out.quota_exceeded.push(operation);
            }
            self.forget_if_idle(tenant);
        }
        Ok(())
    }

    /// The grant of the charge `operation` holds.
    fn grant_held(&self, operation: OperationId) -> Option<AdmissionGrant> {
        self.charges.get(&operation)?.entry.grant.clone()
    }

    /// Takes the tenants whose terms, load or usage moved since the last call: whoever keeps
    /// their standing elsewhere reads these again and no other.
    pub fn take_moved(&mut self) -> BTreeSet<TenantId> {
        std::mem::take(&mut self.moved)
    }

    fn refile(&mut self, tenant: TenantId) -> Result<()> {
        self.moved.insert(tenant);
        let Some(book) = self.tenants.get_mut(&tenant) else {
            return Ok(());
        };
        if let Some(old) = book.filed.take() {
            self.filed.remove(&old);
        }
        let Some(((arrival, _), _)) = book.queue.first_key_value() else {
            self.limited.remove(&tenant);
            return Ok(());
        };
        let standing = book.terms.standing(book.load());
        if standing == TenantStanding::AtRunningLimit {
            self.limited.insert(tenant);
        } else {
            self.limited.remove(&tenant);
        }
        if standing != TenantStanding::Open {
            return Ok(());
        }
        let share = FairShare::of(&book.usage()?, &self.capacity, book.terms.weight);
        let key = FairKey::new(&share, book.terms.guaranteed_share, *arrival, tenant);
        book.filed = Some(key);
        self.filed.insert(key);
        Ok(())
    }

    /// The tenants filed now, best first.
    pub fn filed(&self) -> impl Iterator<Item = &FairKey> {
        self.filed.iter()
    }
}

fn count_phase(phases: &mut [usize; 3], book: &mut TenantBook, phase: ChargePhase, enter: bool) {
    let all = &mut phases[phase as usize];
    *all = if enter {
        all.saturating_add(1)
    } else {
        all.saturating_sub(1)
    };
    let counter = match phase {
        ChargePhase::Admitted => &mut book.admitted,
        ChargePhase::Creating => &mut book.creating,
        ChargePhase::Indeterminate => return,
    };
    *counter = if enter {
        counter.saturating_add(1)
    } else {
        counter.saturating_sub(1)
    };
}

/// The first entry of the tenant's window (its head and [`FIT_SCAN_LIMIT`] after it) that the
/// room holds and that keeps the tenant within its maximum share.
fn admissible(
    book: &TenantBook,
    usage: &ResourceVector,
    capacity: &ResourceVector,
    room: &ResourceVector,
) -> Option<OperationId> {
    for entry in book.queue.values().take(1 + FIT_SCAN_LIMIT) {
        let request = &entry.create.request;
        if !request.fits_in(room) {
            continue;
        }
        // A sum past what a number holds is past every share.
        let Ok(with_it) = usage.checked_add(request) else {
            continue;
        };
        if book.terms.within_max_share(&with_it, capacity) {
            return Some(entry.create.operation);
        }
    }
    None
}

#[cfg(test)]
#[path = "fair.test.rs"]
mod tests;
